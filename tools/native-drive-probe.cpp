#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <winternl.h>
#include <cfapi.h>
#include <iostream>
#include <string>

using Download = int (*)(void*, const void*, unsigned long, wchar_t*, unsigned long);
extern "C" HRESULT telehd_cloud_open(const wchar_t*, const wchar_t*, Download, void*, void**);
extern "C" void telehd_cloud_close(void*);
extern "C" HRESULT telehd_cloud_create(const wchar_t*, const wchar_t*, const void*, unsigned long, long long, unsigned long long);
extern "C" int telehd_cloud_inspect(const wchar_t*, void*, unsigned long*);
extern "C" HRESULT telehd_cloud_mark(HANDLE, const void*, unsigned long, bool);
extern "C" HRESULT telehd_cloud_remove(const wchar_t*, const void*, unsigned long);

const std::string sample(1400007, 'T');

int download(void* context, const void* identity, unsigned long length, wchar_t* path, unsigned long capacity) {
    if (std::string(static_cast<const char*>(identity), length) != "version1") return 0;
    const auto& stage = *static_cast<const std::wstring*>(context);
    if (stage.size() >= capacity) return 0;
    HANDLE file = CreateFileW(stage.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE) return 0;
    DWORD written = 0;
    const bool ok = WriteFile(file, sample.data(), static_cast<DWORD>(sample.size()), &written, nullptr);
    CloseHandle(file);
    if (!ok || written != sample.size()) return 0;
    wcscpy_s(path, capacity, stage.c_str());
    return 1;
}

int wmain(int argc, wchar_t** argv) {
    if (argc != 2) return 1;
    const std::wstring root = argv[1];
    const auto stage = root + L"-staging";
    if (!CreateDirectoryW(root.c_str(), nullptr)) return 2;
    void* drive = nullptr;
    const auto fail = [&](const char* operation, long code) {
        if (drive) telehd_cloud_close(drive);
        CfUnregisterSyncRoot(root.c_str());
        std::cerr << operation << ": 0x" << std::hex << code << '\n';
        return 3;
    };
    auto hr = telehd_cloud_open(root.c_str(), L"T:", download, const_cast<std::wstring*>(&stage), &drive);
    if (FAILED(hr)) return fail("Mount", hr);
    hr = telehd_cloud_create(root.c_str(), L"virtual.txt", "version1", 8, sample.size(), 1700000000000ULL);
    if (FAILED(hr)) return fail("Create placeholder", hr);
    HANDLE file = CreateFileW(L"T:\\virtual.txt", GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE) return fail("Open placeholder through T:", GetLastError());
    std::string bytes(sample.size(), '\0');
    DWORD count = 0;
    const bool read = ReadFile(file, bytes.data(), static_cast<DWORD>(bytes.size()), &count, nullptr);
    const DWORD error = GetLastError();
    CloseHandle(file);
    if (!read || bytes != sample || count != sample.size()) return fail("Read T:", error);

    file = CreateFileW(L"T:\\local.txt", GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ, nullptr, CREATE_NEW, 0, nullptr);
    if (file == INVALID_HANDLE_VALUE) return fail("Create local file through T:", GetLastError());
    WriteFile(file, "local", 5, &count, nullptr);
    hr = telehd_cloud_mark(file, "version2", 8, false);
    CloseHandle(file);
    if (FAILED(hr)) return fail("Mark copied file as synced", hr);

    char data[64]{};
    unsigned long length = sizeof(data);
    const auto local = root + L"\\local.txt";
    if (telehd_cloud_inspect(local.c_str(), data, &length) != 1 || std::string(data, length) != "version2")
        return fail("Verify copied file version", 0);
    telehd_cloud_close(drive);
    drive = nullptr;
    if (GetLogicalDrives() & (1 << 19)) return fail("Unmount T:", 0);

    hr = telehd_cloud_open(root.c_str(), L"T:", download, const_cast<std::wstring*>(&stage), &drive);
    if (FAILED(hr)) return fail("Remount T:", hr);
    hr = telehd_cloud_remove(local.c_str(), "version2", 8);
    if (FAILED(hr)) return fail("Remove synced placeholder", hr);
    telehd_cloud_close(drive);
    drive = nullptr;
    CfUnregisterSyncRoot(root.c_str());
    DeleteFileW((root + L"\\virtual.txt").c_str());
    RemoveDirectoryW(root.c_str());
    std::cout << "PASS: mounted T:, hydrated 1.4 MB, marked a copied file, unmounted and remounted.\n";
}
