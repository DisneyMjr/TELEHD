#define WIN32_LEAN_AND_MEAN
#define UNICODE
#define _UNICODE
#include <windows.h>
#include <winternl.h>
#include <cfapi.h>
#include <shlobj.h>
#include <algorithm>
#include <memory>
#include <new>
#include <string>

using Download = int (*)(void*, const void*, unsigned long, wchar_t*, unsigned long);
struct Drive {
    CF_CONNECTION_KEY connection{};
    std::wstring root, letter, target;
    Download download;
    void* context;
};

static HRESULT transfer(const CF_CALLBACK_INFO* info, long long offset, long long length,
                        const void* data, NTSTATUS status) {
    CF_OPERATION_INFO operation{};
    operation.StructSize = sizeof(operation);
    operation.Type = CF_OPERATION_TYPE_TRANSFER_DATA;
    operation.ConnectionKey = info->ConnectionKey;
    operation.TransferKey = info->TransferKey;
    operation.RequestKey = info->RequestKey;
    CF_OPERATION_PARAMETERS options{};
    options.ParamSize = FIELD_OFFSET(CF_OPERATION_PARAMETERS, TransferData) + sizeof(options.TransferData);
    options.TransferData.Offset.QuadPart = offset;
    options.TransferData.Length.QuadPart = length;
    options.TransferData.Buffer = data;
    options.TransferData.CompletionStatus = status;
    return CfExecute(&operation, &options);
}

static void CALLBACK fetch(const CF_CALLBACK_INFO* info, const CF_CALLBACK_PARAMETERS* request) {
    const auto offset = request->FetchData.RequiredFileOffset.QuadPart;
    const auto length = request->FetchData.RequiredLength.QuadPart;
    const auto fail = [&] { transfer(info, offset, length, nullptr, static_cast<NTSTATUS>(0xC0000001L)); };
    auto* drive = static_cast<Drive*>(info->CallbackContext);
    wchar_t path[32768]{};
    if (!drive->download(drive->context, info->FileIdentity, info->FileIdentityLength, path, ARRAYSIZE(path))) {
        fail();
        return;
    }
    HANDLE file = CreateFileW(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, nullptr, OPEN_EXISTING,
                              FILE_FLAG_SEQUENTIAL_SCAN | FILE_FLAG_DELETE_ON_CLOSE, nullptr);
    if (file == INVALID_HANDLE_VALUE) { DeleteFileW(path); fail(); return; }
    constexpr DWORD block = 1024 * 1024;
    std::unique_ptr<char[]> buffer(new (std::nothrow) char[block]);
    LARGE_INTEGER size{};
    bool ok = buffer && GetFileSizeEx(file, &size) && size.QuadPart == info->FileSize.QuadPart;
    // FULL policy allows the entire file to be supplied, including coalesced reads.
    for (long long position = 0; ok && position < size.QuadPart;) {
        const auto count = static_cast<DWORD>((std::min)(static_cast<long long>(block), size.QuadPart - position));
        DWORD actual = 0;
        ok = ReadFile(file, buffer.get(), count, &actual, nullptr) && actual == count
             && SUCCEEDED(transfer(info, position, count, buffer.get(), 0));
        position += actual;
    }
    CloseHandle(file);
    if (!ok) fail();
}

static void announce(const std::wstring& letter, LONG event) {
    SHChangeNotify(event, SHCNF_PATHW, (letter + L"\\").c_str(), nullptr);
}

extern "C" HRESULT telehd_cloud_open(const wchar_t* root, const wchar_t* letter, Download download,
                                      void* context, Drive** result) {
    auto drive = std::make_unique<Drive>();
    drive->root = root;
    drive->letter = letter;
    drive->target = L"\\??\\" + drive->root;
    drive->download = download;
    drive->context = context;

    wchar_t existing[32768]{};
    bool stale = false;
    if (QueryDosDeviceW(letter, existing, ARRAYSIZE(existing))) {
        stale = drive->target == existing;
        if (!stale) return HRESULT_FROM_WIN32(ERROR_ALREADY_ASSIGNED);
    } else if (GetLastError() != ERROR_FILE_NOT_FOUND) {
        return HRESULT_FROM_WIN32(GetLastError());
    }

    CF_SYNC_REGISTRATION registration{};
    registration.StructSize = sizeof(registration);
    registration.ProviderName = L"TELEHD";
    registration.ProviderVersion = L"1";
    CF_SYNC_POLICIES policies{};
    policies.StructSize = sizeof(policies);
    policies.Hydration.Primary = CF_HYDRATION_POLICY_FULL;
    policies.Population.Primary = CF_POPULATION_POLICY_ALWAYS_FULL;
    policies.InSync = static_cast<CF_INSYNC_POLICY>(CF_INSYNC_POLICY_TRACK_FILE_LAST_WRITE_TIME
        | CF_INSYNC_POLICY_TRACK_FILE_CREATION_TIME);
    auto hr = CfRegisterSyncRoot(root, &registration, &policies, CF_REGISTER_FLAG_NONE);
    if (FAILED(hr)) {
        const auto updated = CfRegisterSyncRoot(root, &registration, &policies, CF_REGISTER_FLAG_UPDATE);
        if (SUCCEEDED(updated)) hr = updated;
    }
    if (FAILED(hr)) return hr;
    const CF_CALLBACK_REGISTRATION callbacks[] = {
        {CF_CALLBACK_TYPE_FETCH_DATA, fetch}, CF_CALLBACK_REGISTRATION_END
    };
    hr = CfConnectSyncRoot(root, callbacks, drive.get(), CF_CONNECT_FLAG_NONE, &drive->connection);
    if (FAILED(hr)) return hr;
    if (!stale && !DefineDosDeviceW(DDD_RAW_TARGET_PATH, letter, drive->target.c_str())) {
        hr = HRESULT_FROM_WIN32(GetLastError());
        CfDisconnectSyncRoot(drive->connection);
        return hr;
    }
    announce(drive->letter, SHCNE_DRIVEADD);
    *result = drive.release();
    return S_OK;
}

extern "C" void telehd_cloud_close(Drive* raw) {
    std::unique_ptr<Drive> drive(raw);
    if (DefineDosDeviceW(DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE | DDD_RAW_TARGET_PATH,
                         drive->letter.c_str(), drive->target.c_str())) {
        announce(drive->letter, SHCNE_DRIVEREMOVED);
    }
    CfDisconnectSyncRoot(drive->connection);
}

extern "C" HRESULT telehd_cloud_create(const wchar_t* parent, const wchar_t* name, const void* identity,
                                        unsigned long length, long long size, unsigned long long modified) {
    CF_PLACEHOLDER_CREATE_INFO entry{};
    entry.RelativeFileName = name;
    entry.FsMetadata.FileSize.QuadPart = size;
    auto time = static_cast<long long>((modified + 11644473600000ULL) * 10000ULL);
    entry.FsMetadata.BasicInfo.CreationTime.QuadPart = time;
    entry.FsMetadata.BasicInfo.LastWriteTime.QuadPart = time;
    entry.FsMetadata.BasicInfo.ChangeTime.QuadPart = time;
    entry.FsMetadata.BasicInfo.FileAttributes = FILE_ATTRIBUTE_NORMAL;
    entry.FileIdentity = identity;
    entry.FileIdentityLength = length;
    entry.Flags = CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC;
    return CfCreatePlaceholders(parent, &entry, 1, CF_CREATE_FLAG_STOP_ON_ERROR, nullptr);
}

// 0 is a regular file, 1 is an in-sync placeholder, and 2 is a modified placeholder.
extern "C" int telehd_cloud_inspect(const wchar_t* path, void* identity, unsigned long* length) {
    WIN32_FIND_DATAW data{};
    HANDLE find = FindFirstFileW(path, &data);
    if (find == INVALID_HANDLE_VALUE) return -1;
    FindClose(find);
    auto state = CfGetPlaceholderStateFromFindData(&data);
    if (!(state & CF_PLACEHOLDER_STATE_PLACEHOLDER)) {
        return data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT ? -1 : 0;
    }
    HANDLE file = CreateFileW(path, FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                              nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, nullptr);
    if (file == INVALID_HANDLE_VALUE) return -1;
    alignas(CF_PLACEHOLDER_BASIC_INFO) unsigned char bytes[sizeof(CF_PLACEHOLDER_BASIC_INFO) + CF_PLACEHOLDER_MAX_FILE_IDENTITY_LENGTH];
    DWORD actual = 0;
    auto hr = CfGetPlaceholderInfo(file, CF_PLACEHOLDER_INFO_BASIC, bytes, sizeof(bytes), &actual);
    CloseHandle(file);
    if (FAILED(hr)) return -1;
    auto* info = reinterpret_cast<const CF_PLACEHOLDER_BASIC_INFO*>(bytes);
    if (info->FileIdentityLength > *length) return -1;
    memcpy(identity, info->FileIdentity, info->FileIdentityLength);
    *length = info->FileIdentityLength;
    return info->InSyncState == CF_IN_SYNC_STATE_IN_SYNC ? 1 : 2;
}

extern "C" HRESULT telehd_cloud_mark(HANDLE file, const void* identity, unsigned long length, bool placeholder) {
    if (placeholder) {
        return CfUpdatePlaceholder(file, nullptr, identity, length, nullptr, 0, CF_UPDATE_FLAG_MARK_IN_SYNC,
                                   nullptr, nullptr);
    }
    return CfConvertToPlaceholder(file, identity, length, CF_CONVERT_FLAG_MARK_IN_SYNC, nullptr, nullptr);
}
extern "C" HRESULT telehd_cloud_remove(const wchar_t* path, const void* identity, unsigned long length) {
    HANDLE file = CreateFileW(path, DELETE | FILE_READ_ATTRIBUTES, FILE_SHARE_READ | FILE_SHARE_DELETE,
                              nullptr, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS, nullptr);
    if (file == INVALID_HANDLE_VALUE) return HRESULT_FROM_WIN32(GetLastError());
    alignas(CF_PLACEHOLDER_BASIC_INFO) unsigned char bytes[sizeof(CF_PLACEHOLDER_BASIC_INFO) + CF_PLACEHOLDER_MAX_FILE_IDENTITY_LENGTH];
    DWORD actual = 0;
    auto hr = CfGetPlaceholderInfo(file, CF_PLACEHOLDER_INFO_BASIC, bytes, sizeof(bytes), &actual);
    auto* info = reinterpret_cast<const CF_PLACEHOLDER_BASIC_INFO*>(bytes);
    if (SUCCEEDED(hr)) {
        if (info->InSyncState != CF_IN_SYNC_STATE_IN_SYNC || info->FileIdentityLength != length
            || memcmp(identity, info->FileIdentity, length) != 0) {
            hr = E_ABORT;
        } else {
            FILE_DISPOSITION_INFO disposition{TRUE};
            if (!SetFileInformationByHandle(file, FileDispositionInfo, &disposition, sizeof(disposition))) {
                hr = HRESULT_FROM_WIN32(GetLastError());
            }
        }
    }
    CloseHandle(file);
    return hr;
}
