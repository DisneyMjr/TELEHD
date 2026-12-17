#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winternl.h>
#include <cfapi.h>
#include <iostream>
#include <string>

const char sample[] = "TELEHD native placeholder";

void CALLBACK fetch(const CF_CALLBACK_INFO* info, const CF_CALLBACK_PARAMETERS*) {
    CF_OPERATION_INFO op{};
    op.StructSize = sizeof(op);
    op.Type = CF_OPERATION_TYPE_TRANSFER_DATA;
    op.ConnectionKey = info->ConnectionKey;
    op.TransferKey = info->TransferKey;
    op.RequestKey = info->RequestKey;
    CF_OPERATION_PARAMETERS p{};
    p.ParamSize = FIELD_OFFSET(CF_OPERATION_PARAMETERS, TransferData) + sizeof(p.TransferData);
    p.TransferData.Buffer = sample;
    p.TransferData.Length.QuadPart = sizeof(sample) - 1;
    auto hr = CfExecute(&op, &p);
    if (FAILED(hr)) std::cerr << "CfExecute: " << std::hex << hr << '\n';
}

int wmain(int argc, wchar_t** argv) {
    if (argc != 2) return 1;
    const std::wstring path = argv[1];
    if (!CreateDirectoryW(path.c_str(), nullptr)) return 2;
    CF_SYNC_REGISTRATION registration{};
    registration.StructSize = sizeof(registration);
    registration.ProviderName = L"TELEHD test";
    registration.ProviderVersion = L"1";
    CF_SYNC_POLICIES policies{};
    policies.StructSize = sizeof(policies);
    policies.Hydration.Primary = CF_HYDRATION_POLICY_FULL;
    policies.Population.Primary = CF_POPULATION_POLICY_ALWAYS_FULL;
    auto result = CfRegisterSyncRoot(path.c_str(), &registration, &policies, CF_REGISTER_FLAG_NONE);
    if (FAILED(result)) { std::cerr << "Register: " << std::hex << result << '\n'; RemoveDirectoryW(path.c_str()); return 3; }
    const CF_CALLBACK_REGISTRATION callbacks[] = {{CF_CALLBACK_TYPE_FETCH_DATA, fetch}, CF_CALLBACK_REGISTRATION_END};
    CF_CONNECTION_KEY connection{};
    bool connected = false, mapped = false;
    const wchar_t* drive = L"T:";
    const auto target = L"\\??\\" + path;
    const auto cleanup = [&]() {
        if (mapped) DefineDosDeviceW(DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE | DDD_RAW_TARGET_PATH, drive, target.c_str());
        if (connected) CfDisconnectSyncRoot(connection);
        CfUnregisterSyncRoot(path.c_str());
        DeleteFileW((path + L"\\virtual.txt").c_str());
        RemoveDirectoryW(path.c_str());
    };
    result = CfConnectSyncRoot(path.c_str(), callbacks, nullptr, CF_CONNECT_FLAG_NONE, &connection);
    if (FAILED(result)) { std::cerr << "Connect: " << std::hex << result << '\n'; cleanup(); return 4; }
    connected = true;
    CF_PLACEHOLDER_CREATE_INFO create{};
    create.RelativeFileName = L"virtual.txt";
    create.FsMetadata.FileSize.QuadPart = sizeof(sample) - 1;
    create.FsMetadata.BasicInfo.FileAttributes = FILE_ATTRIBUTE_NORMAL;
    create.FileIdentity = "test";
    create.FileIdentityLength = 4;
    create.Flags = CF_PLACEHOLDER_CREATE_FLAG_MARK_IN_SYNC;
    result = CfCreatePlaceholders(path.c_str(), &create, 1, CF_CREATE_FLAG_STOP_ON_ERROR, nullptr);
    if (FAILED(result)) { std::cerr << "Placeholder: " << std::hex << result << '\n'; cleanup(); return 5; }
    if ((GetLogicalDrives() & (1 << 19)) || !DefineDosDeviceW(DDD_RAW_TARGET_PATH, drive, target.c_str())) {
        std::cerr << "Map: " << GetLastError() << '\n'; cleanup(); return 6;
    }
    mapped = true;
    HANDLE file = CreateFileW(L"T:\\virtual.txt", GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE) { std::cerr << "Open: " << GetLastError() << '\n'; cleanup(); return 7; }
    char data[sizeof(sample)]{};
    DWORD count = 0;
    const bool read = ReadFile(file, data, sizeof(data), &count, nullptr);
    const DWORD error = GetLastError();
    CloseHandle(file);
    cleanup();
    if (!read || std::string(data, count) != sample) { std::cerr << "Read: " << error << '\n'; return 8; }
    std::cout << "PASS: a placeholder hydrated when opened through T:\\virtual.txt\n";
}
