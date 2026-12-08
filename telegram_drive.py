import asyncio
import ctypes
import json
import os
import re
import tempfile
from ctypes import wintypes
from pathlib import Path

from telethon import TelegramClient, errors, functions, types, utils
from telethon.sessions import StringSession


class Blob(ctypes.Structure):
    _fields_ = [('size', wintypes.DWORD), ('data', ctypes.POINTER(ctypes.c_ubyte))]


def protect(data, decrypt=False):
    buffer = (ctypes.c_ubyte * len(data)).from_buffer_copy(data)
    source, target = Blob(len(data), buffer), Blob()
    crypto = ctypes.WinDLL('crypt32', use_last_error=True)
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.LocalFree.argtypes = [ctypes.c_void_p]
    kernel.LocalFree.restype = ctypes.c_void_p
    function = crypto.CryptUnprotectData if decrypt else crypto.CryptProtectData
    function.argtypes = [ctypes.POINTER(Blob), ctypes.c_void_p, ctypes.c_void_p,
                         ctypes.c_void_p, ctypes.c_void_p, wintypes.DWORD, ctypes.POINTER(Blob)]
    function.restype = wintypes.BOOL
    if not function(ctypes.byref(source), None, None, None, None, 1, ctypes.byref(target)):
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        return ctypes.string_at(target.data, target.size)
    finally:
        kernel.LocalFree(target.data)


def friendly_error(error):
    names = {
        'ApiIdInvalidError': 'Confira o API ID e o API Hash em my.telegram.org.',
        'PhoneNumberInvalidError': 'Confira o número com o código do país e o DDD.',
        'PhoneCodeInvalidError': 'O código está incorreto. Confira no aplicativo do Telegram.',
        'PhoneCodeExpiredError': 'O código expirou. Solicite um novo código.',
        'PasswordHashInvalidError': 'Confira a senha de verificação em duas etapas.',
        'ApiIdPublishedFloodError': 'Essas credenciais foram bloqueadas pelo Telegram. Use as suas próprias.',
        'ChannelPrivateError': 'O canal está indisponível para esta conta.',
        'ChatWriteForbiddenError': 'O Telegram bloqueou o envio neste local.',
        'AuthKeyUnregisteredError': 'A sessão expirou. Feche e reabra o aplicativo para entrar novamente.',
    }
    if isinstance(error, errors.FloodWaitError):
        return f'O Telegram pediu uma pausa de {error.seconds} segundos. Tente depois desse prazo.'
    if isinstance(error, (OSError, TimeoutError)):
        return 'Confira a conexão com o Telegram e o acesso à pasta escolhida.'
    if isinstance(error, ValueError):
        return str(error)
    return names.get(type(error).__name__, f'O Telegram não concluiu a operação ({type(error).__name__}).')


class Drive:
    def __init__(self, settings):
        self.settings = settings
        self.client = None
        self.me = None
        self.phone = None
        self.code_hash = None
        self.channels = {'self': 'me'}
        self.credentials = None
        self.qr_job = None
        self.session_saved = False

    async def connect(self, api_id, api_hash, session=''):
        if not re.fullmatch(r'[1-9][0-9]{0,9}', str(api_id)) or int(api_id) > 2147483647:
            raise ValueError('O API ID deve ser um número válido.')
        if not re.fullmatch(r'[0-9a-fA-F]{32}', api_hash):
            raise ValueError('O API Hash deve ter 32 caracteres hexadecimais.')
        await self.disconnect()
        self.credentials = {'id': int(api_id), 'hash': api_hash}
        self.client = TelegramClient(StringSession(session), int(api_id), api_hash,
                                     device_model='TELEHD', system_version='Windows',
                                     app_version='0.1', lang_code='pt',
                                     connection_retries=1, request_retries=1,
                                     flood_sleep_threshold=0, timeout=10)
        await asyncio.wait_for(self.client.connect(), 30)
        if session and await self.client.is_user_authorized():
            return await self.finish()
        return None

    async def restore(self):
        if self.settings.is_file():
            saved = json.loads(protect(self.settings.read_bytes(), decrypt=True))
            account = await self.connect(saved['id'], saved['hash'], saved['session'])
            return saved['id'], saved['hash'], account
        return '', '', None

    async def finish(self):
        self.me = await self.client.get_me()
        if not self.me:
            raise ValueError('A sessão ainda aguarda confirmação no Telegram.')
        payload = json.dumps({**self.credentials, 'session': self.client.session.save()}).encode()
        temp = self.settings.with_suffix('.tmp')
        self.session_saved = False
        try:
            encrypted = protect(payload)
            self.settings.parent.mkdir(parents=True, exist_ok=True)
            temp.write_bytes(encrypted)
            temp.replace(self.settings)
            self.session_saved = True
        except OSError:
            pass
        return ' '.join(name for name in (self.me.first_name, self.me.last_name) if name) or 'Telegram'

    async def cancel_qr(self):
        if self.qr_job and not self.qr_job.done():
            self.qr_job.cancel()
            await asyncio.gather(self.qr_job, return_exceptions=True)
        self.qr_job = None

    async def start_qr(self, on_code, on_result, on_error):
        await self.cancel_qr()

        async def scan():
            try:
                while True:
                    qr = await self.client.qr_login()
                    waiter = asyncio.create_task(qr.wait())
                    try:
                        await asyncio.sleep(0)
                        on_code(qr.url)
                        await waiter
                        break
                    except asyncio.TimeoutError:
                        continue
                    finally:
                        if not waiter.done():
                            waiter.cancel()
                            await asyncio.gather(waiter, return_exceptions=True)
                on_result(await self.finish())
            except errors.SessionPasswordNeededError:
                on_result(None)
            except Exception as error:
                on_error(error)

        self.qr_job = asyncio.create_task(scan())

    async def request_code(self, phone):
        normalized = re.sub(r'[ ()-]', '', phone)
        if not re.fullmatch(r'\+[1-9][0-9]{7,14}', normalized):
            raise ValueError('Digite o número com +, código do país e DDD.')
        await self.cancel_qr()
        sent = await self.client.send_code_request(normalized)
        self.phone, self.code_hash = normalized, sent.phone_code_hash

    async def confirm_code(self, code):
        if not self.phone or not self.code_hash:
            raise ValueError('Solicite um novo código para continuar.')
        if not re.fullmatch(r'[0-9]{4,10}', code):
            raise ValueError('Digite o código numérico recebido no Telegram.')
        try:
            await self.client.sign_in(phone=self.phone, code=code, phone_code_hash=self.code_hash)
        except errors.SessionPasswordNeededError:
            self.code_hash = None
            return None
        self.code_hash = None
        return await self.finish()

    async def confirm_password(self, password):
        if not password:
            raise ValueError('Digite sua senha de verificação em duas etapas.')
        await self.client.sign_in(password=password)
        return await self.finish()

    def private_channel(self, entity):
        return (isinstance(entity, types.Channel) and entity.broadcast and entity.creator
                and not entity.username and not any(item.active for item in (entity.usernames or [])))

    async def folders(self):
        channels = {'self': 'me'}
        titles = [('self', 'Mensagens salvas')]
        async for dialog in self.client.iter_dialogs():
            if self.private_channel(dialog.entity):
                key = str(dialog.id)
                channels[key] = dialog.input_entity
                titles.append((key, dialog.name))
        self.channels = channels
        return titles

    async def create_folder(self, title):
        title = title.strip()
        if not 1 <= len(title) <= 100:
            raise ValueError('Use de 1 a 100 caracteres no nome da pasta.')
        result = await self.client(functions.channels.CreateChannelRequest(
            title=title, about='Pasta de arquivos criada no TELEHD.', broadcast=True))
        channel = next(item for item in result.chats if isinstance(item, types.Channel))
        key = str(utils.get_peer_id(channel))
        self.channels[key] = utils.get_input_peer(channel)
        return key, channel.title

    async def require_private(self, location):
        if location != 'self':
            peer = self.channels[location]
            result = await self.client(functions.channels.GetFullChannelRequest(peer))
            channel = next((item for item in result.chats if getattr(item, 'id', None) == peer.channel_id), None)
            if not self.private_channel(channel):
                raise ValueError('Marque o canal como privado no Telegram e atualize as pastas.')

    async def files(self, location, search='', offset=0):
        result = []
        async for message in self.client.iter_messages(self.channels[location], limit=51,
                                                      offset_id=offset, search=search or None,
                                                      filter=types.InputMessagesFilterDocument):
            if message.document and message.file:
                result.append((message.id, message.file.name or f'Arquivo-{message.id}',
                               message.file.size, message.date.astimezone()))
        return result[:50], len(result) > 50

    async def upload(self, location, paths, progress):
        await self.require_private(location)
        done, failures = [], []
        for path in paths:
            path = Path(path)
            try:
                if not 1 <= path.stat().st_size <= 2_000_000_000:
                    raise ValueError('O arquivo deve ter de 1 byte a 2 GB.')
                await self.client.send_file(self.channels[location], str(path),
                                            caption=path.name, parse_mode=None, force_document=True,
                                            progress_callback=lambda sent, total: progress(path.name, sent, total))
                done.append(path.name)
            except Exception as error:
                failures.append(f'{path.name}: {friendly_error(error)}')
        return done, failures

    async def download(self, location, message_id, output, progress):
        message = await self.client.get_messages(self.channels[location], ids=message_id)
        if not message or not message.document:
            raise ValueError('O arquivo saiu do Telegram. Atualize a lista.')
        output = Path(output)
        with tempfile.NamedTemporaryFile(dir=output.parent, suffix='.partial', delete=False) as target:
            temp = Path(target.name)
        try:
            with temp.open('wb') as target:
                await self.client.download_media(message, file=target,
                                                 progress_callback=lambda sent, total: progress(output.name, sent, total))
            if temp.stat().st_size != message.file.size:
                raise ValueError('O download ficou incompleto. Tente novamente.')
            temp.replace(output)
        finally:
            temp.unlink(missing_ok=True)

    async def logout(self):
        if not await self.client.log_out():
            raise ValueError('O Telegram não encerrou a sessão. Tente novamente.')
        self.settings.unlink(missing_ok=True)
        self.client = None
        self.me = None
        self.channels = {'self': 'me'}

    async def disconnect(self):
        await self.cancel_qr()
        if self.client:
            await self.client.disconnect()
