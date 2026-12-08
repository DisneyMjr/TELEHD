import asyncio
import json
import os
import queue
import re
import sys
import threading
import tkinter as tk
from pathlib import Path
from tkinter import filedialog, messagebox, simpledialog, ttk
import webbrowser

import qrcode
from telegram_drive import Drive, friendly_error


BG, PANEL, BORDER = '#101420', '#191f30', '#30394d'
TEXT, MUTED, BLUE = '#f1f5ff', '#a8b5ce', '#a2edda'
FONT = 'Segoe UI'
LOGO = Path(__file__).with_name('assets') / 'telehd-logo.png'


def packaged_credentials():
    config = Path(__file__).with_name('_telehd_app.json')
    if not config.is_file():
        return None
    data = json.loads(config.read_text(encoding='utf-8'))
    return str(data['id']), data['hash']


def human_size(size):
    for unit in ('B', 'KB', 'MB', 'GB'):
        if size < 1024 or unit == 'GB':
            return f'{size:.0f} {unit}' if unit == 'B' else f'{size:.1f} {unit}'.replace('.', ',')
        size /= 1024


class App:
    def __init__(self, root, drive=None):
        self.root = root
        self.root.title('TELEHD')
        logo = tk.PhotoImage(master=root, file=LOGO)
        self.brand_mark = logo.subsample(4)
        self.small_mark = logo.subsample(8)
        self.root.iconphoto(True, self.small_mark, self.brand_mark)
        self.root.geometry('1020x690')
        self.root.minsize(770, 620)
        self.root.configure(bg=BG)
        self.root.protocol('WM_DELETE_WINDOW', self.close)
        self.loop = asyncio.new_event_loop()
        threading.Thread(target=self.loop.run_forever, daemon=True).start()
        self.events = queue.SimpleQueue()
        self.drive = drive or Drive(Path(os.environ['LOCALAPPDATA']) / 'TELEHD' / 'sessao.dat')
        self.busy = False
        self.qr_version = 0
        self.about_window = None
        self.settings = ('', '')
        self.app_credentials = packaged_credentials()
        self.folder_rows = []
        self.location = 'self'
        self.message_rows = {}
        self.offsets = [0]
        self.has_next = False
        self.query = ''
        self.status = tk.StringVar(value='Verificando sessão…')
        style = ttk.Style(root)
        style.theme_use('clam')
        style.configure('Treeview', background=PANEL, fieldbackground=PANEL, foreground=TEXT,
                        borderwidth=0, rowheight=37, font=(FONT, 10))
        style.configure('Treeview.Heading', background=BORDER, foreground=TEXT, relief='flat', font=(FONT, 10, 'bold'))
        style.map('Treeview', background=[('selected', BLUE)], foreground=[('selected', BG)])
        style.configure('Horizontal.TProgressbar', background=BLUE, troughcolor=BORDER, borderwidth=0)
        self.frame = tk.Frame(root, bg=BG)
        self.frame.pack(fill='both', expand=True)
        footer = tk.Frame(root, bg=PANEL, padx=23, pady=8)
        footer.pack(side='bottom', fill='x')
        self.label(footer, variable=self.status, color=MUTED, bg=PANEL).pack(side='left', fill='x', expand=True)
        self.bar = ttk.Progressbar(footer, length=135, maximum=100)
        self.bar.pack(side='right', padx=(14, 0))
        self.button(footer, 'Sobre', self.about).pack(side='right')
        self.brand(self.frame).place(relx=.5, rely=.5, anchor='center')
        self.root.after(35, self.tick)
        self.run(self.drive.restore(), self.restored, on_error=self.restore_error)

    def dispatch(self, function, *args):
        self.events.put((function, args))

    def tick(self):
        while not self.events.empty():
            function, args = self.events.get()
            function(*args)
        self.root.after(35, self.tick)

    def run(self, coroutine, callback, status='Conectando ao Telegram…', on_error=None):
        if self.busy:
            coroutine.close()
            return
        self.busy = True
        self.status.set(status)
        self.bar.configure(value=0)
        future = asyncio.run_coroutine_threadsafe(coroutine, self.loop)

        def finish():
            self.busy = False
            self.bar.configure(value=0)
            self.status.set('')
            try:
                result = future.result()
            except Exception as error:
                if on_error:
                    on_error(error)
                else:
                    self.show_error(error)
                return
            callback(result)

        future.add_done_callback(lambda _: self.dispatch(finish))

    def close(self):
        if self.busy and not messagebox.askyesno('Fechar aplicativo', 'Uma operação está em andamento. Fechar mesmo assim?'):
            return
        asyncio.run_coroutine_threadsafe(self.drive.disconnect(), self.loop)
        self.root.destroy()

    def show_error(self, error):
        self.status.set(friendly_error(error))

    def label(self, parent, text='', size=10, bold=False, color=TEXT, bg=BG, variable=None, **kwargs):
        return tk.Label(parent, text=text, textvariable=variable, fg=color, bg=bg,
                        font=(FONT, size, 'bold' if bold else 'normal'), **kwargs)

    def brand(self, parent, small=False):
        bg = PANEL if small else BG
        mark = self.small_mark if small else self.brand_mark
        row = tk.Frame(parent, bg=bg)
        tk.Label(row, image=mark, bg=bg, borderwidth=0).pack(side='left', padx=(0, 8))
        self.label(row, 'TELEHD', size=16 if small else 26, bold=True, bg=bg).pack(side='left')
        return row

    def about(self):
        if self.about_window is not None and self.about_window.winfo_exists():
            self.about_window.lift()
            return self.about_window
        window = tk.Toplevel(self.root)
        self.about_window = window
        window.title('Sobre o TELEHD')
        window.transient(self.root)
        window.configure(bg=BG)
        window.resizable(False, False)
        window.bind('<Escape>', lambda _: window.destroy())
        body = tk.Frame(window, bg=BG, padx=26, pady=22)
        body.pack(fill='both', expand=True)
        self.brand(body).pack(anchor='w')
        self.label(body, 'Desenvolvido por Disney Marketing', size=12, bold=True).pack(anchor='w', pady=(10, 17))
        self.button(body, 'Instagram  @disneymkt',
                    lambda: webbrowser.open('https://www.instagram.com/disneymkt/')).pack(fill='x', pady=(0, 8))
        self.button(body, 'TikTok  @disneymkt',
                    lambda: webbrowser.open('https://www.tiktok.com/@disneymkt')).pack(fill='x')
        close = self.button(body, 'Fechar', window.destroy)
        close.pack(anchor='e', pady=(16, 0))
        close.focus_set()
        return window

    def button(self, parent, text, command, primary=False):
        return tk.Button(parent, text=text, command=command, bg=BLUE if primary else BORDER,
                         fg=BG if primary else TEXT, activebackground=BLUE, activeforeground=BG,
                         font=(FONT, 10, 'bold'), borderwidth=0, padx=15, pady=8, cursor='hand2')

    def entry(self, parent, title, show='', initial=''):
        self.label(parent, title, bold=True, bg=PANEL).pack(anchor='w', pady=(9, 3))
        field = tk.Entry(parent, bg=BG, fg=TEXT, insertbackground=TEXT, font=(FONT, 12),
                         highlightthickness=1, highlightbackground=BORDER, highlightcolor=BLUE, relief='flat', show=show)
        field.insert(0, initial)
        field.pack(fill='x', ipady=6)
        return field

    def page(self, title, intro):
        for child in self.frame.winfo_children():
            child.destroy()
        outer = tk.Frame(self.frame, bg=BG)
        outer.place(relx=.5, rely=.48, anchor='center', width=490)
        self.brand(outer).pack(anchor='w')
        self.label(outer, 'Seus arquivos no Telegram', color=MUTED, size=11).pack(anchor='w', pady=(0, 17))
        card = tk.Frame(outer, bg=PANEL, padx=25, pady=21, highlightthickness=1, highlightbackground=BORDER)
        card.pack(fill='x')
        self.label(card, title, size=18, bold=True, bg=PANEL).pack(anchor='w')
        self.label(card, intro, color=MUTED, bg=PANEL, wraplength=425, justify='left').pack(anchor='w', pady=(4, 10))
        return card

    def restored(self, state):
        api_id, api_hash, account = state
        self.settings = (api_id, api_hash)
        self.open_drive(account) if account else self.begin_login()

    def restore_error(self, error):
        if self.app_credentials:
            self.begin_login()
        else:
            self.setup()
            self.show_error(error)

    def begin_login(self):
        if not self.app_credentials:
            self.setup()
            return

        def unavailable(error):
            panel = self.page('Telegram indisponível', 'Confira a conexão e tente entrar novamente.')
            self.button(panel, 'Tentar novamente', self.begin_login, True).pack(anchor='e')
            self.show_error(error)

        self.run(self.drive.connect(*self.app_credentials), lambda _: self.login('qr'), on_error=unavailable)

    def setup(self):
        self.qr_version += 1
        self.status.set('')
        panel = self.page('Conectar ao Telegram', 'Na primeira vez, informe as credenciais do seu aplicativo do Telegram.')
        api_id = self.entry(panel, 'API ID', initial=self.settings[0])
        api_hash = self.entry(panel, 'API Hash', show='•', initial=self.settings[1])

        def connect():
            self.settings = api_id.get().strip(), api_hash.get().strip()
            self.run(self.drive.connect(*self.settings), lambda _: self.login('qr'))

        actions = tk.Frame(panel, bg=PANEL)
        actions.pack(fill='x', pady=(18, 0))
        self.button(actions, 'Abrir my.telegram.org', lambda: webbrowser.open('https://my.telegram.org')).pack(side='left')
        self.button(actions, 'Continuar', connect, True).pack(side='right')
        api_id.focus_set()
        api_hash.bind('<Return>', lambda _: connect())

    def login(self, mode):
        if self.busy:
            return
        self.qr_version += 1
        version = self.qr_version
        card = self.page('Entrar na sua conta', 'Escolha como quer confirmar o acesso.')
        tabs = tk.Frame(card, bg=PANEL)
        tabs.pack(fill='x', pady=(0, 13))
        self.button(tabs, 'Código QR', lambda: self.login('qr'), mode == 'qr').pack(side='left', padx=(0, 8))
        self.button(tabs, 'Celular', lambda: self.login('phone'), mode == 'phone').pack(side='left')
        if not self.app_credentials:
            self.button(tabs, 'Trocar API', self.restart_login).pack(side='right')
        if mode == 'phone':
            self.run(self.drive.cancel_qr(), lambda _: None, 'Preparando login por celular…')
            phone = self.entry(card, 'Número com DDD', initial='+55 ')
            submit = lambda: self.run(self.drive.request_code(phone.get()), lambda _: self.phone_code())
            self.button(card, 'Enviar código', submit, True).pack(anchor='e', pady=(15, 0))
            phone.bind('<Return>', lambda _: submit())
            phone.focus_set()
            return

        self.label(card, 'Telegram no celular → Configurações → Dispositivos\n→ Conectar dispositivo desktop',
                   color=MUTED, bg=PANEL, justify='center').pack(pady=(0, 10))
        canvas = tk.Canvas(card, width=188, height=188, bg=BG, borderwidth=0, highlightthickness=0)
        canvas.pack()
        canvas.create_text(94, 94, text='Gerando QR Code…', fill=MUTED, font=(FONT, 10))
        url = tk.StringVar()
        link = self.button(card, 'Abrir no Telegram', lambda: webbrowser.open(url.get()), True)
        link.configure(state='disabled')
        link.pack(pady=(12, 0))

        def active(function):
            def enqueue(value):
                self.dispatch(lambda: function(value) if version == self.qr_version else None)
            return enqueue

        def draw(value):
            qr = qrcode.QRCode(border=4)
            qr.add_data(value)
            matrix = qr.get_matrix()
            scale = 188 // len(matrix)
            pad = (188 - len(matrix) * scale) // 2
            canvas.configure(bg='white')
            canvas.delete('all')
            for y, row in enumerate(matrix):
                for x, pixel in enumerate(row):
                    if pixel:
                        left, top = pad + x * scale, pad + y * scale
                        canvas.create_rectangle(left, top, left + scale, top + scale, fill='black', width=0)
            url.set(value)
            link.configure(state='normal')
            self.status.set('Aguardando confirmação no Telegram…')

        def failed(error):
            self.show_error(error)
            canvas.configure(bg=BG)
            canvas.delete('all')
            canvas.create_text(94, 94, text='QR indisponível', fill=MUTED, font=(FONT, 10))
            link.configure(text='Gerar novo QR', command=lambda: self.login('qr'), state='normal')

        self.run(self.drive.start_qr(active(draw), active(self.auth_result), active(failed)), lambda _: None)

    def restart_login(self):
        self.qr_version += 1
        self.run(self.drive.disconnect(), lambda _: self.begin_login())

    def phone_code(self):
        card = self.page('Confirme o código', 'Use o código enviado pelo Telegram para confirmar sua conta.')
        code = self.entry(card, 'Código de confirmação')
        submit = lambda: self.run(self.drive.confirm_code(code.get().strip()), self.auth_result)
        self.button(card, 'Confirmar', submit, True).pack(side='right', pady=(15, 0))
        self.button(card, 'Voltar ou reenviar', lambda: self.login('phone')).pack(side='left', pady=(15, 0))
        code.bind('<Return>', lambda _: submit())
        code.focus_set()

    def auth_result(self, account):
        self.qr_version += 1
        if account:
            self.open_drive(account)
            return
        card = self.page('Verificação em duas etapas', 'Digite a senha que você configurou no Telegram.')
        password = self.entry(card, 'Senha do Telegram', '•')

        def submit():
            value = password.get()
            password.delete(0, 'end')
            self.run(self.drive.confirm_password(value), self.auth_result)

        self.button(card, 'Entrar', submit, True).pack(side='right', pady=(15, 0))
        self.button(card, 'Cancelar', self.restart_login).pack(side='left', pady=(15, 0))
        password.bind('<Return>', lambda _: submit())
        password.focus_set()

    def open_drive(self, account):
        for child in self.frame.winfo_children():
            child.destroy()
        self.location, self.query, self.offsets = 'self', '', [0]
        sidebar = tk.Frame(self.frame, bg=PANEL, width=236, padx=17, pady=22)
        sidebar.pack(side='left', fill='y')
        sidebar.pack_propagate(False)
        workspace = tk.Frame(self.frame, bg=BG, padx=24, pady=22)
        workspace.pack(side='left', fill='both', expand=True)
        self.brand(sidebar, small=True).pack(anchor='w')
        self.label(sidebar, account, color=MUTED, bg=PANEL, width=24, anchor='w').pack(anchor='w', pady=(3, 23))
        if not self.drive.session_saved:
            self.label(sidebar, 'Sessão válida nesta janela', color=MUTED, bg=PANEL).pack(anchor='w', pady=(0, 10))
        self.button(sidebar, '＋ Nova pasta', self.create_folder, True).pack(fill='x', pady=(0, 14))
        self.folder_list = tk.Listbox(sidebar, bg=PANEL, fg=TEXT, font=(FONT, 11), relief='flat',
                                      highlightthickness=0, selectbackground=BLUE, selectforeground=BG, exportselection=False)
        self.folder_list.pack(fill='both', expand=True)
        self.folder_list.bind('<<ListboxSelect>>', self.select_folder)
        self.button(sidebar, 'Atualizar pastas', self.load_folders).pack(fill='x', pady=(12, 5))
        self.button(sidebar, 'Sair da conta', self.logout).pack(fill='x')
        self.title = tk.StringVar(value='Mensagens salvas')
        self.label(workspace, variable=self.title, size=24, bold=True).pack(anchor='w')
        self.label(workspace, 'Documentos armazenados no Telegram', color=MUTED).pack(anchor='w', pady=(3, 16))
        tools = tk.Frame(workspace, bg=BG)
        tools.pack(fill='x', pady=(0, 14))
        self.search = tk.Entry(tools, bg=PANEL, fg=TEXT, insertbackground=TEXT, font=(FONT, 11), relief='flat',
                               highlightthickness=1, highlightbackground=BORDER, highlightcolor=BLUE)
        self.search.pack(side='left', fill='x', expand=True, ipady=8)
        self.search.bind('<Return>', lambda _: self.new_search())
        self.button(tools, 'Buscar', self.new_search).pack(side='left', padx=6)
        self.button(tools, 'Enviar arquivos', self.upload, True).pack(side='right')
        table = tk.Frame(workspace, bg=PANEL)
        table.pack(fill='both', expand=True)
        self.tree = ttk.Treeview(table, columns=('name', 'size', 'date'), show='headings', selectmode='browse')
        for col, label, width in [('name', 'Nome', 250), ('size', 'Tamanho', 92), ('date', 'Data', 115)]:
            self.tree.heading(col, text=label, anchor='w')
            self.tree.column(col, width=width, minwidth=72, stretch=col == 'name')
        scroll = ttk.Scrollbar(table, orient='vertical', command=self.tree.yview)
        self.tree.configure(yscrollcommand=scroll.set)
        scroll.pack(side='right', fill='y')
        self.tree.pack(side='left', fill='both', expand=True)
        self.tree.bind('<Double-1>', lambda _: self.download())
        navigation = tk.Frame(workspace, bg=BG)
        navigation.pack(fill='x', pady=(14, 0))
        self.button(navigation, 'Baixar selecionado', self.download).pack(side='left')
        self.button(navigation, 'Atualizar', self.load_files).pack(side='left', padx=6)
        self.next_button = self.button(navigation, 'Próxima', lambda: self.paginate(True))
        self.next_button.pack(side='right')
        self.prev_button = self.button(navigation, 'Anterior', lambda: self.paginate(False))
        self.prev_button.pack(side='right', padx=6)
        self.next_button.configure(state='disabled')
        self.prev_button.configure(state='disabled')
        self.render_folders([('self', 'Mensagens salvas')])
        self.load_folders()

    def render_folders(self, rows):
        self.folder_rows = rows
        self.folder_list.delete(0, 'end')
        if self.location not in dict(rows):
            self.location, self.offsets = 'self', [0]
        for index, (key, title) in enumerate(rows):
            self.folder_list.insert('end', title)
            if self.location == key:
                self.title.set(title)
                self.folder_list.selection_set(index)

    def load_folders(self):
        def ready(rows):
            self.render_folders(rows)
            self.load_files()
        self.run(self.drive.folders(), ready, 'Buscando pastas no Telegram…')

    def select_folder(self, _):
        selected = self.folder_list.curselection()
        if not selected or self.busy:
            self.folder_list.selection_clear(0, 'end')
            for index, (key, _) in enumerate(self.folder_rows):
                if self.location == key:
                    self.folder_list.selection_set(index)
            return
        key, title = self.folder_rows[selected[0]]
        if key == self.location:
            return
        self.location, self.offsets, self.query = key, [0], ''
        self.search.delete(0, 'end')
        self.title.set(title)
        self.render_files(([], False))
        self.load_files()

    def load_files(self):
        self.run(self.drive.files(self.location, self.query, self.offsets[-1]), self.render_files, 'Buscando arquivos…')

    def new_search(self):
        if not self.busy:
            self.query = self.search.get().strip()
            self.offsets = [0]
            self.load_files()

    def paginate(self, next_page):
        if self.busy:
            return
        offsets = self.offsets.copy()
        if next_page and self.has_next and self.message_rows:
            offsets.append(next(reversed(self.message_rows)))
        elif not next_page and len(offsets) > 1:
            offsets.pop()
        else:
            return

        def ready(result):
            self.offsets = offsets
            self.render_files(result)

        self.run(self.drive.files(self.location, self.query, offsets[-1]), ready, 'Buscando arquivos…')

    def render_files(self, result):
        rows, self.has_next = result
        self.message_rows = {row[0]: row[1] for row in rows}
        self.tree.delete(*self.tree.get_children())
        for key, name, size, date in rows:
            self.tree.insert('', 'end', iid=str(key), values=(name, human_size(size or 0), date.strftime('%d/%m/%Y')))
        self.status.set(f'{len(rows)} arquivo(s) nesta página' if rows else 'Nenhum documento encontrado.')
        self.next_button.configure(state='normal' if self.has_next else 'disabled')
        self.prev_button.configure(state='normal' if len(self.offsets) > 1 else 'disabled')

    def create_folder(self):
        if self.busy:
            return
        title = simpledialog.askstring('Nova pasta', 'Nome do novo canal privado no Telegram', parent=self.root)
        if title:
            def created(row):
                self.location, self.offsets, self.query = row[0], [0], ''
                self.search.delete(0, 'end')
                self.render_folders([*self.folder_rows, row])
                self.render_files(([], False))
                self.load_files()
            self.run(self.drive.create_folder(title), created, 'Criando canal privado…')

    def progress(self, name, current, total):
        self.dispatch(self.status.set, f'{name[:38]} · {human_size(current)} de {human_size(total)}')
        self.dispatch(self.bar.configure, {'value': 100 * current / total if total else 0})

    def upload(self):
        if self.busy:
            return
        paths = filedialog.askopenfilenames(title='Arquivos para enviar', parent=self.root)
        if paths:
            def sent(result):
                done, failures = result
                if failures:
                    messagebox.showwarning('Resultado do envio', f'{len(done)} enviados.\n\n' + '\n'.join(failures[:8]))
                self.offsets, self.query = [0], ''
                self.search.delete(0, 'end')
                self.load_files()
            self.run(self.drive.upload(self.location, paths, self.progress), sent, 'Enviando ao Telegram…')

    def download(self):
        if self.busy or not self.tree.selection():
            return
        key = int(self.tree.selection()[0])
        name = re.sub(r'[<>:"/\\|?*\x00-\x1f]', '_', self.message_rows[key]).strip(' .') or 'arquivo'
        output = filedialog.asksaveasfilename(initialfile=name, parent=self.root, title='Salvar arquivo')
        if output:
            self.run(self.drive.download(self.location, key, output, self.progress),
                     lambda _: self.status.set('Download concluído.'), 'Baixando do Telegram…')

    def logout(self):
        if not self.busy and messagebox.askyesno('Sair da conta', 'Encerrar a sessão do TELEHD no Telegram?'):
            self.run(self.drive.logout(), lambda _: self.begin_login(), 'Encerrando a sessão…')


def smoke_test(marker):
    import traceback

    try:
        window = tk.Tk()
        window.withdraw()
        logo = tk.PhotoImage(master=window, file=LOGO)
        assert (logo.width(), logo.height()) == (256, 256)
        window.iconphoto(True, logo.subsample(8))
        shell = App.__new__(App)
        shell.root = window
        shell.about_window = None
        shell.brand_mark = logo.subsample(4)
        about = shell.about()
        labels = {child.cget('text') for child in about.winfo_children()[0].winfo_children()
                  if isinstance(child, (tk.Label, tk.Button))}
        assert {'Desenvolvido por Disney Marketing', 'Instagram  @disneymkt', 'TikTok  @disneymkt'} <= labels
        about.destroy()
        qr = qrcode.QRCode(border=4)
        qr.add_data('tg://login?token=local-check')
        assert len(qr.get_matrix()) > 20
        assert human_size(1024) == '1,0 KB'
        window.update_idletasks()
        window.destroy()
        credentials = packaged_credentials()
        if credentials:
            api_id, api_hash = credentials
            assert int(api_id) > 0 and re.fullmatch(r'[0-9a-fA-F]{32}', api_hash)
        marker.write_text('TELEHD_OK_DIRECT' if credentials else 'TELEHD_OK', encoding='utf-8')
    except Exception:
        marker.write_text(traceback.format_exc(), encoding='utf-8')
        raise SystemExit(1)


if __name__ == '__main__':
    if len(sys.argv) == 3 and sys.argv[1] == '--smoke-test':
        smoke_test(Path(sys.argv[2]))
    else:
        window = tk.Tk()
        App(window)
        window.mainloop()
