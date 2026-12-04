#define UNICODE
#define _UNICODE
#include <windows.h>
#include <shlobj.h>
#include <tlhelp32.h>
#include <psapi.h>
#include <wrl/client.h>

#include <gdiplus.h>
#include <dwmapi.h>
#pragma comment(lib, "dwmapi.lib")
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <map>
#include <memory>
#include <string>
#include <vector>

namespace {
constexpr int PathField = 101;
constexpr int BrowseButton = 102;
constexpr int PlayButton = 103;
constexpr int PreloadButton = 104;
constexpr int StatusField = 105;
constexpr int SettingsButton = 106;
constexpr int BackButton = 107;
constexpr int PathLabel = 108;
constexpr int GraphicsTitle = 109;
constexpr int GraphicsHint = 110;
constexpr int HomeHint = 111;
constexpr int ImportSaveButton = 112;
constexpr int TitleField = 113;
constexpr int SaveProfileLabel = 114;
constexpr int SaveProfileCombo = 115;
constexpr int NewProfileButton = 116;
constexpr int GraphicsLabelFirst = 220;
constexpr UINT_PTR PreloadTimer = 1;
HANDLE preloadProcess = nullptr;
constexpr int GraphicsFirst = 200;
constexpr COLORREF Background = RGB(8, 23, 29);
constexpr COLORREF Foreground = RGB(224, 240, 247);
HBRUSH backgroundBrush = nullptr;
HFONT titleFont = nullptr;
HFONT buttonFont = nullptr;
std::unique_ptr<Gdiplus::Image> artwork;
// The button under the mouse (0: none), looked at by `HoverTimer`.
int hoveredButton = 0;
constexpr UINT_PTR HoverTimer = 2;

struct Choice { const wchar_t* label; const char* value; };
struct GraphicSetting { const wchar_t* label; const char* key; Choice options[7]; };
constexpr GraphicSetting Settings[] = {
    // The RTche engine's own settings (read by `ROCKSTCHE-motor.exe play`, also changed by F1 in the game).
    {L"Renderização", "RTCHE_FSR", {{L"Nativo AA (1440p)", "nativo"}, {L"Qualidade (1080p → 1440p)", "qualidade"}, {L"Equilíbrio (960p → 1440p)", "equilibrio"}, {L"Desempenho (720p → 1440p)", "desempenho"}, {L"1080p nativo (sem upscale)", "1080nativo"}, {L"FSR (720p → 1080p)", "720p1080"}}},
    {L"Geração de quadros", "RTCHE_FG", {{L"FSR 3 FG (2×)", "fsr3"}, {L"FSR 4 FG (RX 9000)", "fsr4"}, {L"Desligada", "0"}}},
    {L"Limite de FPS na tela", "RTCHE_FPS", {{L"30 FPS", "30"}, {L"40 FPS", "40"}, {L"50 FPS", "50"}, {L"60 FPS", "60"}}},
    {L"Painel F3 ao abrir", "RTCHE_PANEL", {{L"Ligado", "1"}, {L"Desligado", "0"}}},
    {L"Janela", "RTCHE_WINDOW", {{L"Tela cheia sem borda", "borderless"}, {L"Janela", "windowed"}}},
};

std::filesystem::path LauncherFolder()
{
    wchar_t path[32768]{};
    const DWORD size = GetModuleFileNameW(nullptr, path, ARRAYSIZE(path));
    if (!size || size >= ARRAYSIZE(path)) {
        throw std::runtime_error("launcher path unavailable");
    }
    return std::filesystem::path(path).parent_path();
}

std::filesystem::path ProfileFolder()
{
    wchar_t path[MAX_PATH]{};
    if (FAILED(SHGetFolderPathW(nullptr, CSIDL_LOCAL_APPDATA, nullptr, SHGFP_TYPE_CURRENT, path))) {
        throw std::runtime_error("profile folder unavailable");
    }
    return std::filesystem::path(path) / L"ScarlettPC";
}

bool IsSettingLine(const std::string& line, const std::string& key)
{
    return line.compare(0, key.size(), key) == 0 &&
           line.size() > key.size() && line[key.size()] == '=';
}

void SaveGraphics(HWND window, const std::filesystem::path& folder)
{
    const auto profile = folder / L"scarlett-pc-settings.txt";
    std::map<std::string, std::string> changes;
    for (int i = 0; i < ARRAYSIZE(Settings); ++i) {
        if (!GetPropW(GetDlgItem(window, GraphicsFirst + i), L"Changed")) {
            continue;
        }
        const auto selected = SendDlgItemMessageW(window, GraphicsFirst + i, CB_GETCURSEL, 0, 0);
        if (selected > 0) {
            changes.emplace(Settings[i].key, Settings[i].options[selected - 1].value);
        }
    }
    if (changes.empty()) {
        return;
    }

    std::string contents;
    if (std::filesystem::exists(profile)) {
        std::ifstream input(profile, std::ios::binary);
        if (!input) {
            throw std::runtime_error("profile unreadable");
        }
        for (std::string line; std::getline(input, line);) {
            bool replaced = false;
            for (const auto& change : changes) {
                if (IsSettingLine(line, change.first)) {
                    replaced = true;
                    break;
                }
            }
            if (!replaced) {
                if (!line.empty() && line.back() == '\r') line.pop_back();
                contents += line + "\r\n";
            }
        }
        if (input.bad()) {
            throw std::runtime_error("profile read failed");
        }
    }
    for (const auto& [key, value] : changes) {
        contents += key + "=" + value + "\r\n";
    }

    std::filesystem::create_directories(folder);
    wchar_t temporary[MAX_PATH]{};
    if (!GetTempFileNameW(folder.c_str(), L"gfx", 0, temporary)) {
        throw std::runtime_error("temporary profile unavailable");
    }
    std::ofstream output(temporary, std::ios::binary | std::ios::trunc);
    output << contents;
    output.close();
    if (!output || !MoveFileExW(temporary, profile.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(temporary);
        throw std::runtime_error("profile save failed");
    }
}
constexpr wchar_t GameExe[] = L"game_scarlett_master.exe";

std::filesystem::path LoadGameFolder()
{
    std::ifstream input(ProfileFolder() / L"game-folder.txt", std::ios::binary);
    std::string saved;
    if (std::getline(input, saved) && !saved.empty()) {
        return std::filesystem::u8path(saved);
    }
    const auto beside = LauncherFolder();
    return std::filesystem::is_regular_file(beside / GameExe) ? beside : std::filesystem::path{};
}

void SaveGameFolder(const std::filesystem::path& path)
{
    const auto profile = ProfileFolder();
    std::filesystem::create_directories(profile);
    wchar_t temporary[MAX_PATH]{};
    if (!GetTempFileNameW(profile.c_str(), L"dir", 0, temporary)) {
        throw std::runtime_error("temporary folder setting unavailable");
    }
    std::ofstream output(temporary, std::ios::binary | std::ios::trunc);
    output << path.u8string();
    output.close();
    if (!output || !MoveFileExW(temporary, (profile / L"game-folder.txt").c_str(),
                               MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(temporary);
        throw std::runtime_error("folder setting save failed");
    }
}

HWND AddControl(HWND parent, const wchar_t* type, const wchar_t* text, DWORD style,
                int x, int y, int width, int height, int id = 0)
{
    const DWORD edge = id == PathField ? WS_EX_CLIENTEDGE : 0;
    HWND control = CreateWindowExW(edge, type, text, WS_CHILD | WS_VISIBLE | style,
        x, y, width, height, parent, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)),
        GetModuleHandleW(nullptr), nullptr);
    SendMessageW(control, WM_SETFONT, reinterpret_cast<WPARAM>(GetStockObject(DEFAULT_GUI_FONT)), TRUE);
    return control;
}

bool VictoryIsRunning()
{
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) {
        throw std::runtime_error("process enumeration failed");
    }
    PROCESSENTRY32W process{sizeof(process)};
    bool found = false;
    if (Process32FirstW(snapshot, &process)) {
        do {
            found = _wcsicmp(process.szExeFile, L"victory.exe") == 0 ||
                    _wcsicmp(process.szExeFile, L"ScarlettPC-victory.exe") == 0 ||
                    _wcsicmp(process.szExeFile, L"ROCKSTCHE-motor.exe") == 0;
        } while (!found && Process32NextW(snapshot, &process));
    }
    CloseHandle(snapshot);
    return found;
}

// ---------------------------------------------------------------------------
// Modo espera: while the game runs, background programs get low CPU priority
// and their memory is trimmed (it comes back from the page file when they
// are used). Nothing is closed. Everything is put back when the game exits.
// Never touched: Windows itself, Explorer, the antivirus, Claude.
constexpr UINT GameEnded = WM_APP + 1;

struct Standby {
    const wchar_t* exe;
    bool efficiency; // also Windows "efficiency mode" (EcoQoS); not for audio/voice apps
};
constexpr Standby StandbyApps[] = {
    {L"ChatGPT.exe", true},        {L"chrome.exe", true},          {L"msedge.exe", true},
    {L"firefox.exe", true},        {L"opera.exe", true},           {L"brave.exe", true},
    {L"vivaldi.exe", true},        {L"OneDrive.exe", true},        {L"steam.exe", true},
    {L"steamwebhelper.exe", true}, {L"EpicGamesLauncher.exe", true}, {L"EpicWebHelper.exe", true},
    {L"ms-teams.exe", true},       {L"Teams.exe", true},           {L"WhatsApp.exe", true},
    {L"Telegram.exe", true},       {L"Discord.exe", false},        {L"Spotify.exe", false},
};

struct Lowered {
    HANDLE process;
    DWORD oldPriority;
    bool efficiency;
};
std::vector<Lowered> lowered;
HANDLE gameProcess = nullptr;

void StandbyLog(const std::wstring& line)
{
    try {
        const auto folder = ProfileFolder() / L"logs";
        std::filesystem::create_directories(folder);
        std::wofstream log(folder / L"modo-espera.log", std::ios::app);
        SYSTEMTIME t{};
        GetLocalTime(&t);
        wchar_t stamp[32]{};
        swprintf_s(stamp, L"%02u:%02u:%02u ", t.wHour, t.wMinute, t.wSecond);
        log << stamp << line << L"\n";
    } catch (...) {
    }
}

void SetEfficiency(HANDLE process, bool on)
{
    PROCESS_POWER_THROTTLING_STATE state{};
    state.Version = PROCESS_POWER_THROTTLING_CURRENT_VERSION;
    // On: execution speed throttled (EcoQoS). Off: back to Windows' own choice.
    state.ControlMask = on ? PROCESS_POWER_THROTTLING_EXECUTION_SPEED : 0;
    state.StateMask = on ? PROCESS_POWER_THROTTLING_EXECUTION_SPEED : 0;
    SetProcessInformation(process, ProcessPowerThrottling, &state, sizeof(state));
}

void StandbyOn(DWORD gamePid)
{
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return;
    PROCESSENTRY32W entry{sizeof(entry)};
    size_t freed = 0;
    int count = 0;
    if (Process32FirstW(snapshot, &entry)) {
        do {
            if (entry.th32ProcessID == gamePid) continue;
            const Standby* app = nullptr;
            for (const auto& s : StandbyApps) {
                if (_wcsicmp(entry.szExeFile, s.exe) == 0) { app = &s; break; }
            }
            if (!app) continue;
            HANDLE process = OpenProcess(PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA |
                                         SYNCHRONIZE, FALSE, entry.th32ProcessID);
            if (!process) continue;
            const DWORD old = GetPriorityClass(process);
            if (!old) { CloseHandle(process); continue; }
            PROCESS_MEMORY_COUNTERS memory{sizeof(memory)};
            const bool measured = GetProcessMemoryInfo(process, &memory, sizeof(memory)) != 0;
            SetPriorityClass(process, app->efficiency ? IDLE_PRIORITY_CLASS : BELOW_NORMAL_PRIORITY_CLASS);
            if (app->efficiency) SetEfficiency(process, true);
            EmptyWorkingSet(process);
            PROCESS_MEMORY_COUNTERS after{sizeof(after)};
            if (measured && GetProcessMemoryInfo(process, &after, sizeof(after)) && after.WorkingSetSize < memory.WorkingSetSize) {
                freed += memory.WorkingSetSize - after.WorkingSetSize;
            }
            lowered.push_back({process, old, app->efficiency});
            ++count;
        } while (Process32NextW(snapshot, &entry));
    }
    CloseHandle(snapshot);
    StandbyLog(L"jogo aberto: " + std::to_wstring(count) + L" processos em modo espera, " +
               std::to_wstring(freed >> 20) + L" MB de RAM liberados");
}

void StandbyOff()
{
    int count = 0;
    for (const auto& l : lowered) {
        // Programs closed meanwhile are skipped.
        if (WaitForSingleObject(l.process, 0) == WAIT_TIMEOUT) {
            SetPriorityClass(l.process, l.oldPriority);
            if (l.efficiency) SetEfficiency(l.process, false);
            ++count;
        }
        CloseHandle(l.process);
    }
    lowered.clear();
    StandbyLog(L"jogo fechado: " + std::to_wstring(count) + L" processos voltaram ao normal");
}

DWORD WINAPI WaitForGame(void* window)
{
    WaitForSingleObject(gameProcess, INFINITE);
    PostMessageW(static_cast<HWND>(window), GameEnded, 0, 0);
    return 0;
}

void Browse(HWND window)
{
    using Microsoft::WRL::ComPtr;
    ComPtr<IFileOpenDialog> dialog;
    DWORD options = 0;
    if (FAILED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(dialog.GetAddressOf()))) ||
        FAILED(dialog->GetOptions(&options)) ||
        FAILED(dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST))) {
        throw std::runtime_error("folder picker unavailable");
    }
    dialog->SetTitle(L"Selecione a pasta do jogo");
    const auto current = LoadGameFolder();
    ComPtr<IShellItem> initial;
    if (!current.empty() &&
        SUCCEEDED(SHCreateItemFromParsingName(current.c_str(), nullptr, IID_PPV_ARGS(initial.GetAddressOf())))) {
        dialog->SetFolder(initial.Get());
    }
    const HRESULT result = dialog->Show(window);
    if (result == HRESULT_FROM_WIN32(ERROR_CANCELLED)) {
        return;
    }
    ComPtr<IShellItem> item;
    PWSTR raw = nullptr;
    if (FAILED(result) || FAILED(dialog->GetResult(item.GetAddressOf())) ||
        FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &raw))) {
        throw std::runtime_error("folder selection failed");
    }
    const std::unique_ptr<wchar_t, decltype(&CoTaskMemFree)> path(raw, CoTaskMemFree);
    const std::filesystem::path folder(path.get());
    if (!std::filesystem::is_regular_file(folder / GameExe)) {
        MessageBoxW(window, L"Escolha a pasta que contém game_scarlett_master.exe.",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    SaveGameFolder(folder);
    SetDlgItemTextW(window, PathField, folder.c_str());
    SetDlgItemTextW(window, StatusField, L"Pasta do jogo salva.");
}

// ---------------------------------------------------------------------------
// Importar save: copies another launcher's save (VIctory or another launcher,
// or an older layout with the slots straight in `saves`) into this profile.
// The save in use is kept beside it as `saves-backup-<date>` first.
constexpr wchar_t TitleId[] = L"7952987A";
constexpr wchar_t SaveUser[] = L"0009000000000001";
constexpr wchar_t SaveContainer[] = L"00000000-0000-0000-0000-00007952987a";

bool IsSlotFolder(const std::filesystem::path& folder)
{
    const auto name = folder.filename().wstring();
    return name.rfind(L"Player~", 0) == 0 || name.rfind(L"SARC", 0) == 0 ||
           name.rfind(L"SettingsProfileSettings~", 0) == 0;
}

// The newest file written under `folder`'s slots.
std::filesystem::file_time_type NewestIn(const std::filesystem::path& folder)
{
    std::filesystem::file_time_type newest{};
    std::error_code error;
    for (auto it = std::filesystem::recursive_directory_iterator(folder, error);
         !error && it != std::filesystem::recursive_directory_iterator(); it.increment(error)) {
        if (it->is_regular_file(error)) {
            newest = (std::max)(newest, it->last_write_time(error));
        }
    }
    return newest;
}

// The folder whose subfolders are the save slots, searched from `start` down
// a few levels (the user may pick `7952987A`, `saves` or the slots' folder).
// A copied `7952987A` also holds old copies beside `saves` (`saves-backup-...`,
// `saves-stage-old-slots-...`, `saves-import-...`): the slots under a folder
// named `saves` come first, any under a `saves-...` copy last, and among equals
// the most recently written.
std::filesystem::path FindSlots(const std::filesystem::path& start)
{
    std::vector<std::filesystem::path> found;
    std::vector<std::filesystem::path> level{start};
    for (int depth = 0; depth < 5 && !level.empty(); ++depth) {
        std::vector<std::filesystem::path> next;
        for (const auto& folder : level) {
            std::error_code error;
            bool slots = false;
            std::vector<std::filesystem::path> below;
            for (const auto& entry : std::filesystem::directory_iterator(folder, error)) {
                if (!entry.is_directory(error)) continue;
                if (IsSlotFolder(entry.path())) {
                    slots = true;
                } else {
                    below.push_back(entry.path());
                }
            }
            if (slots) {
                found.push_back(folder);
            } else {
                next.insert(next.end(), below.begin(), below.end());
            }
        }
        level = std::move(next);
    }
    auto rank = [&](const std::filesystem::path& folder) {
        int copy = 0, saves = 0;
        for (const auto& part : std::filesystem::relative(folder, start)) {
            const auto name = part.wstring();
            if (_wcsnicmp(name.c_str(), L"saves-", 6) == 0) copy = 1;
            if (_wcsicmp(name.c_str(), L"saves") == 0) saves = 1;
        }
        return std::make_pair(saves - copy * 2, NewestIn(folder));
    };
    std::filesystem::path best;
    std::pair<int, std::filesystem::file_time_type> bestRank{};
    for (const auto& folder : found) {
        const auto r = rank(folder);
        if (best.empty() || r > bestRank) {
            best = folder;
            bestRank = r;
        }
    }
    return best;
}

bool Inside(const std::filesystem::path& path, const std::filesystem::path& folder)
{
    std::error_code error;
    const auto a = std::filesystem::weakly_canonical(path, error).wstring();
    const auto b = std::filesystem::weakly_canonical(folder, error).wstring();
    return !b.empty() && a.size() >= b.size() && _wcsnicmp(a.c_str(), b.c_str(), b.size()) == 0 &&
           (a.size() == b.size() || a[b.size()] == L'\\' || a[b.size()] == L'/');
}

void ImportSave(HWND window)
{
    using Microsoft::WRL::ComPtr;
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Feche o jogo antes de importar um save.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        return;
    }
    ComPtr<IFileOpenDialog> dialog;
    DWORD options = 0;
    if (FAILED(CoCreateInstance(CLSID_FileOpenDialog, nullptr, CLSCTX_INPROC_SERVER,
                                IID_PPV_ARGS(dialog.GetAddressOf()))) ||
        FAILED(dialog->GetOptions(&options)) ||
        FAILED(dialog->SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST))) {
        throw std::runtime_error("folder picker unavailable");
    }
    dialog->SetTitle(L"Selecione a pasta do save (por exemplo a pasta saves do outro launcher)");
    const HRESULT result = dialog->Show(window);
    if (result == HRESULT_FROM_WIN32(ERROR_CANCELLED)) {
        return;
    }
    ComPtr<IShellItem> item;
    PWSTR raw = nullptr;
    if (FAILED(result) || FAILED(dialog->GetResult(item.GetAddressOf())) ||
        FAILED(item->GetDisplayName(SIGDN_FILESYSPATH, &raw))) {
        throw std::runtime_error("folder selection failed");
    }
    const std::unique_ptr<wchar_t, decltype(&CoTaskMemFree)> picked(raw, CoTaskMemFree);
    const std::filesystem::path chosen(picked.get());

    const auto slots = FindSlots(chosen);
    if (slots.empty()) {
        MessageBoxW(window,
                    L"Não encontrei um save nessa pasta.\n\nEscolha a pasta \"saves\" do outro launcher "
                    L"(nela ou dentro dela ficam pastas como Player~... e SARC...~...).",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    const auto title = ProfileFolder() / L"data" / TitleId;
    const auto saves = title / L"saves";
    // A `saves-backup-...` beside it may be imported back; the save in use not.
    if (Inside(slots, saves)) {
        MessageBoxW(window, L"Essa pasta já é o save do ROCKSTCHE. Escolha a pasta do outro launcher.",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    if (MessageBoxW(window,
                    (L"Importar o save de:\n" + slots.wstring() +
                     L"\n\nO save atual do ROCKSTCHE será guardado como backup, ao lado dele.").c_str(),
                    L"ROCKSTCHE", MB_OKCANCEL | MB_ICONQUESTION) != IDOK) {
        return;
    }

    SYSTEMTIME t{};
    GetLocalTime(&t);
    wchar_t stamp[32]{};
    swprintf_s(stamp, L"%04u%02u%02u-%02u%02u%02u", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    const auto backup = title / (std::wstring(L"saves-backup-") + stamp);
    std::error_code error;
    const bool hadSave = std::filesystem::exists(saves, error);
    if (hadSave) {
        std::filesystem::rename(saves, backup, error);
        if (error) {
            MessageBoxW(window, L"Não consegui guardar o save atual (a pasta está em uso?). Nada foi alterado.",
                        L"ROCKSTCHE", MB_OK | MB_ICONERROR);
            return;
        }
    }
    const auto target = saves / SaveUser / SaveContainer;
    std::filesystem::create_directories(target, error);
    if (!error) {
        for (const auto& entry : std::filesystem::directory_iterator(slots, error)) {
            if (error) break;
            const auto to = target / entry.path().filename();
            if (entry.is_directory(error)) {
                std::filesystem::copy(entry.path(), to, std::filesystem::copy_options::recursive |
                                                       std::filesystem::copy_options::overwrite_existing, error);
            } else {
                std::filesystem::copy_file(entry.path(), to, std::filesystem::copy_options::overwrite_existing, error);
            }
            if (error) break;
        }
    }
    if (error) {
        // Put the save in use back as it was.
        std::error_code ignored;
        std::filesystem::remove_all(saves, ignored);
        if (hadSave) std::filesystem::rename(backup, saves, ignored);
        MessageBoxW(window, L"A cópia do save falhou. O save anterior foi mantido.", L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return;
    }
    const std::wstring done = hadSave
        ? L"Save importado. O save anterior está guardado em:\n" + backup.wstring()
        : std::wstring(L"Save importado.");
    MessageBoxW(window, done.c_str(), L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
    SetDlgItemTextW(window, StatusField, L"Save importado. Já pode abrir o jogo.");
}

void ShowGraphics(HWND window, bool show);

void Launch(HWND window, bool preload)
{
    const auto folder = LoadGameFolder();
    const auto game = folder / GameExe;
    const auto launcher = LauncherFolder();
    const auto victory = launcher / L"ROCKSTCHE-motor.exe";
    if (folder.empty() || !std::filesystem::is_regular_file(game)) {
        ShowGraphics(window, true);
        MessageBoxW(window, L"Selecione em Configurações a pasta que contém game_scarlett_master.exe.",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    if (victory.empty() || !std::filesystem::is_regular_file(victory)) {
        MessageBoxW(window, L"Mantenha ROCKSTCHE-motor.exe na mesma pasta que ROCKSTCHE.exe.",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Já há uma sessão do jogo ou um pré-carregamento em andamento.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        return;
    }

    const auto data = ProfileFolder();
    SaveGraphics(window, data);
    if (!SetEnvironmentVariableW(L"VICTORY_HOME", data.c_str()) ||
        !SetEnvironmentVariableW(L"SCARLETT_PC_PROFILE", L"1")) {
        MessageBoxW(window, L"Não foi possível preparar o perfil do ROCKSTCHE.",
                    L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return;
    }
    for (const wchar_t* name : {L"VICTORY_CONFIG", L"VICTORY_GAME_DIR", L"VICTORY_CACHE_DIR",
                               L"VICTORY_DATA_DIR", L"VICTORY_LOG", L"VICTORY_LOG_FILE",
                               L"VICTORY_FIDELITYFX_DIR", L"VICTORY_STREAMLINE_DIR"}) {
        SetEnvironmentVariableW(name, nullptr);
    }
    // The RTche engine reads its settings (RTCHE_*) from the profile itself.
    std::wstring command = L"\"" + victory.wstring() + L"\" play \"" + game.wstring() + L"\"";
    if (preload) {
        command += L" --preload-only";
    }
    STARTUPINFOW startup{sizeof(startup)};
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(victory.c_str(), command.data(), nullptr, nullptr, FALSE, preload ? CREATE_NEW_CONSOLE : 0, nullptr,
                        game.parent_path().c_str(), &startup, &process)) {
        const std::wstring error = L"Falha ao iniciar o motor do ROCKSTCHE. Código do Windows: " +
                                   std::to_wstring(GetLastError());
        MessageBoxW(window, error.c_str(), L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return;
    }
    CloseHandle(process.hThread);
    if (preload && SetTimer(window, PreloadTimer, 500, nullptr)) {
        preloadProcess = process.hProcess;
        EnableWindow(GetDlgItem(window, PlayButton), FALSE);
        EnableWindow(GetDlgItem(window, PreloadButton), FALSE);
        SetDlgItemTextW(window, StatusField, L"Pré-carregando. Acompanhe o progresso na janela de comandos.");
        return;
    }
    if (preload) {
        CloseHandle(process.hProcess);
        SetDlgItemTextW(window, StatusField, L"Acompanhe o pré-carregamento na janela de comandos.");
        return;
    }
    // Modo espera while the game runs; the launcher waits hidden and puts
    // everything back when the game closes.
    StandbyOn(process.dwProcessId);
    gameProcess = process.hProcess;
    ShowWindow(window, SW_HIDE);
    HANDLE waiter = CreateThread(nullptr, 0, WaitForGame, window, 0, nullptr);
    if (waiter) {
        CloseHandle(waiter);
    } else {
        StandbyOff();
        CloseHandle(gameProcess);
        gameProcess = nullptr;
        DestroyWindow(window);
    }
}

void ShowGraphics(HWND window, bool show)
{
    for (int id : {SettingsButton, PlayButton, PreloadButton, HomeHint, SaveProfileLabel, SaveProfileCombo, NewProfileButton}) {
        ShowWindow(GetDlgItem(window, id), show ? SW_HIDE : SW_SHOW);
    }
    for (int id : {GraphicsTitle, GraphicsHint, BackButton, ImportSaveButton, PathLabel, PathField, BrowseButton}) {
        ShowWindow(GetDlgItem(window, id), show ? SW_SHOW : SW_HIDE);
    }
    for (int i = 0; i < ARRAYSIZE(Settings); ++i) {
        ShowWindow(GetDlgItem(window, GraphicsFirst + i), show ? SW_SHOW : SW_HIDE);
        ShowWindow(GetDlgItem(window, GraphicsLabelFirst + i), show ? SW_SHOW : SW_HIDE);
    }
    SetFocus(GetDlgItem(window, show ? BrowseButton : SettingsButton));
}

// The ROCKSTCHE colours (as extras/banner.svg): red, orange, amber.
void SetBrandColours(Gdiplus::LinearGradientBrush& brush)
{
    const Gdiplus::Color colours[] = {Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 106, 61), Gdiplus::Color(255, 179, 71)};
    const Gdiplus::REAL places[] = {0.0f, 0.5f, 1.0f};
    brush.SetInterpolationColors(colours, places, 3);
}

// `text` from (x, y), letter by letter `spacing` apart, in the brand gradient;
// returns where it ends.
float DrawBrandText(Gdiplus::Graphics& canvas, const wchar_t* text, float x, float y, float size, float spacing)
{
    Gdiplus::FontFamily black(L"Segoe UI Black");
    Gdiplus::FontFamily plain(L"Segoe UI");
    const bool hasBlack = black.GetLastStatus() == Gdiplus::Ok;
    Gdiplus::Font font(hasBlack ? &black : &plain, size, hasBlack ? Gdiplus::FontStyleItalic : Gdiplus::FontStyleBoldItalic, Gdiplus::UnitPixel);
    Gdiplus::StringFormat format(Gdiplus::StringFormat::GenericTypographic());
    float width = 0;
    std::vector<float> widths;
    for (const wchar_t* c = text; *c; ++c) {
        Gdiplus::RectF box;
        canvas.MeasureString(c, 1, &font, Gdiplus::PointF(0, 0), &format, &box);
        widths.push_back(box.Width);
        width += box.Width + (c[1] ? spacing : 0);
    }
    // (Past the last letter's slant too: the gradient would start over there.)
    Gdiplus::LinearGradientBrush brush(Gdiplus::PointF(x, 0), Gdiplus::PointF(x + width + size * 0.3f, 0), Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 179, 71));
    SetBrandColours(brush);
    brush.SetWrapMode(Gdiplus::WrapModeTileFlipX);
    float at = x;
    for (size_t i = 0; text[i]; ++i) {
        canvas.DrawString(&text[i], 1, &font, Gdiplus::PointF(at, y), &format, &brush);
        at += widths[i] + spacing;
    }
    return x + width;
}

// The title, as the banner: heavy italic letters in the brand gradient and a bar under them.
void DrawTitle(const DRAWITEMSTRUCT& item)
{
    FillRect(item.hDC, &item.rcItem, backgroundBrush);
    Gdiplus::Graphics canvas(item.hDC);
    canvas.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
    canvas.SetTextRenderingHint(Gdiplus::TextRenderingHintAntiAliasGridFit);
    const float x = static_cast<float>(item.rcItem.left) + 2;
    const float end = DrawBrandText(canvas, L"ROCKSTCHE", x, static_cast<float>(item.rcItem.top), 52.0f, 3.0f);
    Gdiplus::LinearGradientBrush bar(Gdiplus::PointF(x, 0), Gdiplus::PointF(end, 0), Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 179, 71));
    SetBrandColours(bar);
    const float top = static_cast<float>(item.rcItem.top) + 70;
    Gdiplus::GraphicsPath shape;
    shape.AddArc(x, top, 6.0f, 6.0f, 90, 180);
    shape.AddArc(end - 6.0f, top, 6.0f, 6.0f, 270, 180);
    shape.CloseFigure();
    canvas.FillPath(&bar, &shape);
}

void RoundedRect(Gdiplus::GraphicsPath& path, float x, float y, float w, float h, float d)
{
    path.AddArc(x, y, d, d, 180, 90);
    path.AddArc(x + w - d, y, d, d, 270, 90);
    path.AddArc(x + w - d, y + h - d, d, d, 0, 90);
    path.AddArc(x, y + h - d, d, d, 90, 90);
    path.CloseFigure();
}

// The ROCKSTCHE mark (as rockstche-marca.ico): a dark card with the R, on a soft shadow.
void DrawMark(Gdiplus::Graphics& canvas, float x, float y, float s)
{
    const float r = s * 0.36f;
    for (int i = 4; i >= 1; --i) {
        Gdiplus::GraphicsPath shadow;
        const float grow = static_cast<float>(i) * 4.0f;
        RoundedRect(shadow, x - grow + 6, y - grow + 12, s + grow * 2, s + grow * 2, r + grow * 2);
        Gdiplus::SolidBrush dark(Gdiplus::Color(static_cast<BYTE>(34 - i * 6), 0, 0, 0));
        canvas.FillPath(&dark, &shadow);
    }
    Gdiplus::GraphicsPath card;
    RoundedRect(card, x, y, s, s, r);
    Gdiplus::LinearGradientBrush back(Gdiplus::PointF(x, y), Gdiplus::PointF(x + s, y + s), Gdiplus::Color(13, 17, 23), Gdiplus::Color(27, 36, 48));
    canvas.FillPath(&back, &card);
    Gdiplus::LinearGradientBrush rim(Gdiplus::PointF(x, y), Gdiplus::PointF(x + s, y + s), Gdiplus::Color(150, 255, 106, 61), Gdiplus::Color(30, 255, 179, 71));
    Gdiplus::Pen edge(&rim, 1.5f);
    canvas.DrawPath(&edge, &card);
    Gdiplus::FontFamily black(L"Segoe UI Black");
    Gdiplus::FontFamily plain(L"Segoe UI");
    const bool hasBlack = black.GetLastStatus() == Gdiplus::Ok;
    Gdiplus::Font font(hasBlack ? &black : &plain, s * 0.62f, hasBlack ? Gdiplus::FontStyleItalic : Gdiplus::FontStyleBoldItalic, Gdiplus::UnitPixel);
    Gdiplus::StringFormat centre;
    centre.SetAlignment(Gdiplus::StringAlignmentCenter);
    centre.SetLineAlignment(Gdiplus::StringAlignmentCenter);
    Gdiplus::LinearGradientBrush letter(Gdiplus::PointF(x, y), Gdiplus::PointF(x + s, y), Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 179, 71));
    SetBrandColours(letter);
    canvas.DrawString(L"R", 1, &font, Gdiplus::RectF(x, y - s * 0.04f, s, s), &centre, &letter);
    canvas.FillRectangle(&letter, x + s * 0.22f, y + s * 0.80f, s * 0.56f, s * 0.05f);
}

// Beside the buttons: the artwork if there is one (rockstche-avatar.png), or
// the mark on an orange glow with speed streaks, and the line of the banner.
void DrawPanel(HDC target, int left, int top, int width, int height)
{
    HDC dc = CreateCompatibleDC(target);
    HBITMAP bitmap = CreateCompatibleBitmap(target, width, height);
    const auto previous = SelectObject(dc, bitmap);
    RECT all{0, 0, width, height};
    FillRect(dc, &all, backgroundBrush);
    {
        Gdiplus::Graphics canvas(dc);
        canvas.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        canvas.SetTextRenderingHint(Gdiplus::TextRenderingHintAntiAliasGridFit);
        canvas.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);
        if (artwork && artwork->GetLastStatus() == Gdiplus::Ok) {
            canvas.DrawImage(artwork.get(), Gdiplus::Rect(0, 0, width, height));
        } else {
            const float w = static_cast<float>(width);
            const float size = 250.0f, markX = (w - size) / 2, markY = 52.0f;
            Gdiplus::GraphicsPath glowShape;
            glowShape.AddEllipse(w / 2 - 205, markY + size / 2 - 175, 410.0f, 350.0f);
            Gdiplus::PathGradientBrush glow(&glowShape);
            glow.SetCenterColor(Gdiplus::Color(78, 255, 96, 48));
            Gdiplus::Color edge(0, 255, 96, 48);
            int count = 1;
            glow.SetSurroundColors(&edge, &count);
            canvas.FillPath(&glow, &glowShape);
            // Streaks, slanted like the letters, trailing off to the left.
            const float streaks[][3] = {{78, 150, 0.55f}, {104, 105, 0.35f}, {196, 170, 0.6f}, {232, 120, 0.4f}, {258, 85, 0.3f}};
            for (const auto& s : streaks) {
                const float y = markY + s[0], length = s[1];
                const float right = markX + 14;
                Gdiplus::LinearGradientBrush streak(Gdiplus::PointF(right - length, 0), Gdiplus::PointF(right, 0),
                    Gdiplus::Color(0, 255, 106, 61), Gdiplus::Color(static_cast<BYTE>(255 * s[2]), 255, 140, 66));
                Gdiplus::GraphicsPath bar;
                RoundedRect(bar, right - length, y, length, 5.0f, 5.0f);
                canvas.FillPath(&streak, &bar);
            }
            DrawMark(canvas, markX, markY, size);
            Gdiplus::FontFamily plain(L"Segoe UI");
            Gdiplus::Font note(&plain, 15.0f, Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
            Gdiplus::StringFormat centre;
            centre.SetAlignment(Gdiplus::StringAlignmentCenter);
            Gdiplus::SolidBrush grey(Gdiplus::Color(150, 167, 182));
            canvas.DrawString(L"motor e launcher · otimizado para AMD Radeon", -1, &note,
                              Gdiplus::RectF(0, markY + size + 40, w, 24), &centre, &grey);
        }
    }
    BitBlt(target, left, top, width, height, dc, 0, 0, SRCCOPY);
    SelectObject(dc, previous);
    DeleteObject(bitmap);
    DeleteDC(dc);
}

// A thin bar in the brand gradient along the window's bottom edge.
void DrawBottomLine(HDC dc, const RECT& client)
{
    Gdiplus::Graphics canvas(dc);
    const float w = static_cast<float>(client.right);
    Gdiplus::LinearGradientBrush line(Gdiplus::PointF(0, 0), Gdiplus::PointF(w, 0), Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 179, 71));
    SetBrandColours(line);
    canvas.FillRectangle(&line, 0.0f, static_cast<float>(client.bottom) - 3, w, 3.0f);
}

Gdiplus::Color Mix(Gdiplus::Color a, Gdiplus::Color b, float t)
{
    auto m = [t](BYTE x, BYTE y) { return static_cast<BYTE>(x + (y - x) * t); };
    return Gdiplus::Color(m(a.GetA(), b.GetA()), m(a.GetR(), b.GetR()), m(a.GetG(), b.GetG()), m(a.GetB(), b.GetB()));
}

// Buttons: "Abrir jogo" in the brand gradient, the others dark with a gradient
// rim; lighter under the mouse ([`hoveredButton`]), darker while pressed.
void DrawButton(const DRAWITEMSTRUCT& item)
{
    const bool disabled = (item.itemState & ODS_DISABLED) != 0;
    const bool pressed = (item.itemState & ODS_SELECTED) != 0;
    const bool primary = item.CtlID == PlayButton;
    const bool hover = !disabled && !pressed && hoveredButton == static_cast<int>(item.CtlID);
    const int width = item.rcItem.right - item.rcItem.left;
    const int height = item.rcItem.bottom - item.rcItem.top;
    HDC dc = CreateCompatibleDC(item.hDC);
    HBITMAP bitmap = CreateCompatibleBitmap(item.hDC, width, height);
    const auto previous = SelectObject(dc, bitmap);
    RECT all{0, 0, width, height};
    FillRect(dc, &all, backgroundBrush);
    {
        Gdiplus::Graphics canvas(dc);
        canvas.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        const float x = 1.5f, y = 1.5f, w = static_cast<float>(width) - 3, h = static_cast<float>(height) - 3;
        Gdiplus::GraphicsPath shape;
        RoundedRect(shape, x, y, w, h, 18.0f);
        const Gdiplus::Color white(255, 255, 255), black(0, 0, 0);
        if (disabled) {
            Gdiplus::SolidBrush grey(Gdiplus::Color(38, 50, 60));
            canvas.FillPath(&grey, &shape);
        } else if (primary) {
            const float light = hover ? 0.18f : 0.0f, dark = pressed ? 0.22f : 0.0f;
            const Gdiplus::Color colours[] = {
                Mix(Mix(Gdiplus::Color(237, 28, 36), white, light), black, dark),
                Mix(Mix(Gdiplus::Color(255, 106, 61), white, light), black, dark),
                Mix(Mix(Gdiplus::Color(255, 179, 71), white, light), black, dark)};
            const Gdiplus::REAL places[] = {0.0f, 0.5f, 1.0f};
            Gdiplus::LinearGradientBrush fill(Gdiplus::PointF(x, 0), Gdiplus::PointF(x + w, 0), colours[0], colours[2]);
            fill.SetInterpolationColors(colours, places, 3);
            canvas.FillPath(&fill, &shape);
            // A gloss on the upper half.
            Gdiplus::GraphicsPath gloss;
            RoundedRect(gloss, x + 2, y + 2, w - 4, h / 2 - 1, 14.0f);
            Gdiplus::LinearGradientBrush shine(Gdiplus::PointF(0, y), Gdiplus::PointF(0, y + h / 2 + 2),
                Gdiplus::Color(pressed ? 20 : 70, 255, 255, 255), Gdiplus::Color(0, 255, 255, 255));
            shine.SetWrapMode(Gdiplus::WrapModeTileFlipXY);
            canvas.FillPath(&shine, &gloss);
        } else {
            const Gdiplus::Color top = pressed ? Gdiplus::Color(14, 20, 28) : hover ? Gdiplus::Color(44, 58, 74) : Gdiplus::Color(28, 39, 52);
            const Gdiplus::Color bottom = pressed ? Gdiplus::Color(20, 28, 38) : hover ? Gdiplus::Color(28, 38, 50) : Gdiplus::Color(18, 26, 35);
            Gdiplus::LinearGradientBrush fill(Gdiplus::PointF(0, y), Gdiplus::PointF(0, y + h), top, bottom);
            canvas.FillPath(&fill, &shape);
        }
        if (!disabled && !primary) {
            Gdiplus::LinearGradientBrush rim(Gdiplus::PointF(x, 0), Gdiplus::PointF(x + w, 0), Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 179, 71));
            SetBrandColours(rim);
            Gdiplus::Pen edge(&rim, hover ? 2.2f : 1.4f);
            canvas.DrawPath(&edge, &shape);
        }
        if ((item.itemState & ODS_FOCUS) && !(item.itemState & ODS_NOFOCUSRECT)) {
            Gdiplus::GraphicsPath inner;
            RoundedRect(inner, x + 3, y + 3, w - 6, h - 6, 14.0f);
            Gdiplus::Pen focus(Gdiplus::Color(110, 255, 255, 255), 1.0f);
            focus.SetDashStyle(Gdiplus::DashStyleDot);
            canvas.DrawPath(&focus, &inner);
        }
    }
    wchar_t label[128]{};
    GetWindowTextW(item.hwndItem, label, ARRAYSIZE(label));
    const auto previousFont = SelectObject(dc, buttonFont);
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, disabled ? RGB(110, 128, 140) : primary || hover ? RGB(255, 255, 255) : Foreground);
    RECT text = all;
    if (pressed) OffsetRect(&text, 0, 1);
    DrawTextW(dc, label, -1, &text, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, previousFont);
    BitBlt(item.hDC, item.rcItem.left, item.rcItem.top, width, height, dc, 0, 0, SRCCOPY);
    SelectObject(dc, previous);
    DeleteObject(bitmap);
    DeleteDC(dc);
}

bool IsButton(int id)
{
    return id == PlayButton || id == SettingsButton || id == PreloadButton || id == BackButton ||
           id == ImportSaveButton || id == BrowseButton || id == NewProfileButton;
}

// ---------------------------------------------------------------------------
// Perfis de save: each profile has a whole `saves` folder of its own (the
// game's autosave too), so two players never write over each other. The
// profile in use lies where the engine reads it (`data\7952987A\saves`); the
// others wait in `data\7952987A\perfis\<name>\saves`. Changing profile moves
// the folders (renames on one disk: nothing is copied, nothing is lost); the
// one in use is named in `save-profile.txt`.
constexpr wchar_t DefaultProfile[] = L"Principal";

std::filesystem::path TitleFolder() { return ProfileFolder() / L"data" / TitleId; }
std::filesystem::path ProfilesFolder() { return TitleFolder() / L"perfis"; }

std::wstring ActiveProfile()
{
    std::ifstream input(ProfileFolder() / L"save-profile.txt", std::ios::binary);
    std::string saved;
    if (std::getline(input, saved)) {
        if (!saved.empty() && saved.back() == '\r') saved.pop_back();
        if (!saved.empty()) return std::filesystem::u8path(saved).wstring();
    }
    return DefaultProfile;
}

void SetActiveProfile(const std::wstring& name)
{
    const auto profile = ProfileFolder();
    std::filesystem::create_directories(profile);
    wchar_t temporary[MAX_PATH]{};
    if (!GetTempFileNameW(profile.c_str(), L"prf", 0, temporary)) {
        throw std::runtime_error("temporary profile name unavailable");
    }
    std::ofstream output(temporary, std::ios::binary | std::ios::trunc);
    output << std::filesystem::path(name).u8string();
    output.close();
    if (!output || !MoveFileExW(temporary, (profile / L"save-profile.txt").c_str(),
                               MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(temporary);
        throw std::runtime_error("profile name save failed");
    }
}

// The profile in use first, then the others by name.
std::vector<std::wstring> SaveProfiles()
{
    const auto active = ActiveProfile();
    std::vector<std::wstring> others;
    std::error_code error;
    for (const auto& entry : std::filesystem::directory_iterator(ProfilesFolder(), error)) {
        const auto name = entry.path().filename().wstring();
        if (entry.is_directory(error) && _wcsicmp(name.c_str(), active.c_str()) != 0) {
            others.push_back(name);
        }
    }
    std::sort(others.begin(), others.end(), [](const std::wstring& a, const std::wstring& b) {
        return _wcsicmp(a.c_str(), b.c_str()) < 0;
    });
    others.insert(others.begin(), active);
    return others;
}

bool ValidProfileName(const std::wstring& name)
{
    if (name.empty() || name.size() > 24 || name.front() == L' ' || name.back() == L' ') return false;
    for (const wchar_t c : name) {
        if (!(iswalnum(c) || c == L' ' || c == L'-' || c == L'_')) return false;
    }
    return true;
}

void FillProfiles(HWND window)
{
    HWND combo = GetDlgItem(window, SaveProfileCombo);
    SendMessageW(combo, CB_RESETCONTENT, 0, 0);
    for (const auto& name : SaveProfiles()) {
        SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(name.c_str()));
    }
    SendMessageW(combo, CB_SETCURSEL, 0, 0);
}

// Puts `to`'s saves where the engine reads them and the ones in use in their
// own profile's folder. Nothing changes if any step fails.
bool SwitchProfile(HWND window, const std::wstring& to)
{
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Feche o jogo antes de trocar o perfil de save.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        return false;
    }
    const auto from = ActiveProfile();
    if (_wcsicmp(from.c_str(), to.c_str()) == 0) return true;
    const auto saves = TitleFolder() / L"saves";
    const auto parkedFolder = ProfilesFolder() / from;
    const auto parked = parkedFolder / L"saves";
    const auto incoming = ProfilesFolder() / to / L"saves";
    std::error_code error;
    std::filesystem::create_directories(parkedFolder, error);
    if (!error && std::filesystem::exists(parked, error)) {
        // (Not expected: an older copy is kept aside, never written over.)
        SYSTEMTIME t{};
        GetLocalTime(&t);
        wchar_t stamp[48]{};
        swprintf_s(stamp, L"saves-antigo-%04u%02u%02u-%02u%02u%02u", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        std::filesystem::rename(parked, parkedFolder / stamp, error);
    }
    const bool hadSave = !error && std::filesystem::exists(saves, error);
    if (!error && hadSave) {
        std::filesystem::rename(saves, parked, error);
    }
    if (error) {
        MessageBoxW(window, L"Não consegui guardar o save do perfil atual (a pasta está em uso?). Nada foi alterado.",
                    L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return false;
    }
    if (std::filesystem::exists(incoming, error)) {
        std::filesystem::rename(incoming, saves, error);
        if (error) {
            std::error_code ignored;
            if (hadSave) std::filesystem::rename(parked, saves, ignored);
            MessageBoxW(window, L"Não consegui trocar o save. O perfil anterior continua em uso.",
                        L"ROCKSTCHE", MB_OK | MB_ICONERROR);
            return false;
        }
    }
    try {
        SetActiveProfile(to);
    } catch (const std::exception&) {
        std::error_code ignored;
        std::filesystem::rename(saves, incoming, ignored);
        if (hadSave) std::filesystem::rename(parked, saves, ignored);
        MessageBoxW(window, L"Não consegui gravar a troca de perfil. O perfil anterior continua em uso.",
                    L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return false;
    }
    return true;
}

// A small window asking for the new profile's name; empty if cancelled.
struct AskState { std::wstring text; bool done = false; bool ok = false; };
AskState* asking = nullptr;
constexpr int AskEdit = 301;

LRESULT CALLBACK AskProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
{
    switch (message) {
    case WM_COMMAND:
        if (LOWORD(wParam) == IDOK || LOWORD(wParam) == IDCANCEL) {
            if (asking) {
                asking->ok = LOWORD(wParam) == IDOK;
                wchar_t text[64]{};
                GetDlgItemTextW(window, AskEdit, text, ARRAYSIZE(text));
                asking->text = text;
                asking->done = true;
            }
            return 0;
        }
        break;
    case WM_CLOSE:
        if (asking) asking->done = true;
        return 0;
    case WM_CTLCOLORSTATIC: {
        HDC dc = reinterpret_cast<HDC>(wParam);
        SetTextColor(dc, Foreground);
        SetBkColor(dc, Background);
        return reinterpret_cast<LRESULT>(backgroundBrush);
    }
    case WM_DRAWITEM: {
        const auto& item = *reinterpret_cast<DRAWITEMSTRUCT*>(lParam);
        if (item.CtlType != ODT_BUTTON) break;
        DrawButton(item);
        return TRUE;
    }
    }
    return DefWindowProcW(window, message, wParam, lParam);
}

std::wstring AskProfileName(HWND owner)
{
    static bool registered = false;
    if (!registered) {
        WNDCLASSW ask{};
        ask.hInstance = GetModuleHandleW(nullptr);
        ask.lpfnWndProc = AskProc;
        ask.lpszClassName = L"RockstcheAskWindow";
        ask.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        ask.hbrBackground = backgroundBrush;
        registered = RegisterClassW(&ask) != 0;
    }
    RECT box{};
    GetWindowRect(owner, &box);
    constexpr int width = 400, height = 190;
    HWND window = CreateWindowExW(WS_EX_DLGMODALFRAME, L"RockstcheAskWindow", L"Novo perfil de save",
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        (box.left + box.right - width) / 2, (box.top + box.bottom - height) / 2, width, height,
        owner, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!window) return {};
    const BOOL dark = TRUE;
    DwmSetWindowAttribute(window, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
    const COLORREF caption = Background;
    DwmSetWindowAttribute(window, 35 /* DWMWA_CAPTION_COLOR */, &caption, sizeof caption);
    AddControl(window, L"STATIC", L"Nome do perfil (por exemplo, o nome de quem joga):", 0, 20, 16, 360, 20);
    HWND edit = AddControl(window, L"EDIT", L"", WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL, 20, 42, 345, 28, AskEdit);
    SendMessageW(edit, EM_LIMITTEXT, 24, 0);
    AddControl(window, L"BUTTON", L"Criar", WS_TABSTOP | BS_OWNERDRAW, 20, 88, 165, 42, IDOK);
    AddControl(window, L"BUTTON", L"Cancelar", WS_TABSTOP | BS_OWNERDRAW, 200, 88, 165, 42, IDCANCEL);
    AskState state;
    asking = &state;
    EnableWindow(owner, FALSE);
    ShowWindow(window, SW_SHOW);
    SetFocus(edit);
    MSG message{};
    while (!state.done && GetMessageW(&message, nullptr, 0, 0) > 0) {
        if (!IsDialogMessageW(window, &message)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    asking = nullptr;
    EnableWindow(owner, TRUE);
    DestroyWindow(window);
    SetForegroundWindow(owner);
    if (message.message == WM_QUIT) PostQuitMessage(static_cast<int>(message.wParam));
    return state.ok ? state.text : std::wstring{};
}

void NewProfile(HWND window)
{
    std::wstring name = AskProfileName(window);
    while (!name.empty() && name.back() == L' ') name.pop_back();
    while (!name.empty() && name.front() == L' ') name.erase(name.begin());
    if (name.empty()) return;
    if (!ValidProfileName(name)) {
        MessageBoxW(window, L"Use só letras, números, espaço, - ou _ (até 24).", L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    for (const auto& existing : SaveProfiles()) {
        if (_wcsicmp(existing.c_str(), name.c_str()) == 0) {
            MessageBoxW(window, L"Já existe um perfil com esse nome.", L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
            return;
        }
    }
    std::filesystem::create_directories(ProfilesFolder() / name);
    if (MessageBoxW(window, (L"Perfil \"" + name + L"\" criado, sem save (o jogo começa do início).\n\n"
                             L"Usar esse perfil agora?\nPara pôr um save nele, use depois Configurações → Importar save.").c_str(),
                    L"ROCKSTCHE", MB_YESNO | MB_ICONQUESTION) == IDYES &&
        SwitchProfile(window, name)) {
        SetDlgItemTextW(window, StatusField, (L"Perfil de save: " + name + L".").c_str());
    }
    FillProfiles(window);
}

LRESULT CALLBACK WindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
{
    switch (message) {
    case WM_CREATE: {
        AddControl(window, L"STATIC", L"ROCKSTCHE", SS_OWNERDRAW, 28, 18, 420, 78, TitleField);
        std::filesystem::path folder;
        try { folder = LoadGameFolder(); } catch (const std::exception&) {}
        AddControl(window, L"STATIC", L"Pasta do jogo", 0, 30, 124, 410, 20, PathLabel);
        AddControl(window, L"EDIT", folder.c_str(), WS_TABSTOP | ES_AUTOHSCROLL | ES_READONLY,
                   30, 148, 270, 33, PathField);
        AddControl(window, L"BUTTON", L"Escolher pasta", WS_TABSTOP | BS_OWNERDRAW,
                   306, 146, 138, 37, BrowseButton);

        std::map<std::string, std::string> saved;
        try {
            std::ifstream input(ProfileFolder() / L"scarlett-pc-settings.txt");
            for (std::string line; std::getline(input, line);) {
                const auto delimiter = line.find('=');
                if (delimiter != std::string::npos) {
                    saved[line.substr(0, delimiter)] = line.substr(delimiter + 1);
                }
            }
        } catch (const std::exception&) {
            // The profile directory may not exist until the first run.
        }

        AddControl(window, L"STATIC", L"Configurações", 0, 30, 96, 410, 22, GraphicsTitle);
        for (int i = 0; i < ARRAYSIZE(Settings); ++i) {
            const int row = 195 + i * 36;
            const auto& setting = Settings[i];
            AddControl(window, L"STATIC", setting.label, 0, 30, row + 3, 248, 20, GraphicsLabelFirst + i);
            HWND combo = AddControl(window, L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL,
                                    281, row, 163, 195, GraphicsFirst + i);
            SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(L"Manter perfil"));
            int selected = 0;
            for (int option = 0; setting.options[option].label; ++option) {
                const auto& choice = setting.options[option];
                SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(choice.label));
                if (saved[setting.key] == choice.value) {
                    selected = option + 1;
                }
            }
            SendMessageW(combo, CB_SETCURSEL, selected, 0);
        }
        AddControl(window, L"STATIC", L"Escolha a geração de quadros separadamente. As opções em 1080p deixam o FG desligado se você não escolher. Vale ao abrir o jogo.",
                   0, 30, 372, 414, 32, GraphicsHint);
        AddControl(window, L"BUTTON", L"Voltar", WS_TABSTOP | BS_OWNERDRAW,
                   30, 408, 170, 44, BackButton);
        AddControl(window, L"BUTTON", L"Importar save", WS_TABSTOP | BS_OWNERDRAW,
                   214, 408, 230, 44, ImportSaveButton);
        AddControl(window, L"BUTTON", L"Abrir jogo", WS_TABSTOP | BS_OWNERDRAW,
                   30, 217, 414, 57, PlayButton);
        AddControl(window, L"BUTTON", L"Configurações", WS_TABSTOP | BS_OWNERDRAW,
                   30, 292, 199, 46, SettingsButton);
        AddControl(window, L"BUTTON", L"Pré-carregar shaders", WS_TABSTOP | BS_OWNERDRAW,
                   245, 292, 199, 46, PreloadButton);
        AddControl(window, L"STATIC", L"F1 no jogo abre as configurações. F3 mostra os FPS.",
                   0, 30, 366, 414, 36, HomeHint);
        AddControl(window, L"STATIC", L"", 0, 30, 470, 414, 38, StatusField);
        AddControl(window, L"STATIC", L"Perfil de save", 0, 30, 124, 270, 20, SaveProfileLabel);
        AddControl(window, L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL,
                   30, 151, 270, 240, SaveProfileCombo);
        AddControl(window, L"BUTTON", L"Novo perfil", WS_TABSTOP | BS_OWNERDRAW,
                   306, 146, 138, 37, NewProfileButton);
        try { FillProfiles(window); } catch (const std::exception&) {}
        ShowGraphics(window, false);
        SetTimer(window, HoverTimer, 40, nullptr);
        return 0;
    }
    case WM_SETCURSOR:
        if (IsButton(GetDlgCtrlID(reinterpret_cast<HWND>(wParam))) && IsWindowEnabled(reinterpret_cast<HWND>(wParam))) {
            SetCursor(LoadCursorW(nullptr, IDC_HAND));
            return TRUE;
        }
        break;
    case WM_PAINT: {
        PAINTSTRUCT paint{};
        HDC dc = BeginPaint(window, &paint);
        DrawPanel(dc, 466, 48, 412, 412);
        RECT client{};
        GetClientRect(window, &client);
        DrawBottomLine(dc, client);
        EndPaint(window, &paint);
        return 0;
    }
    case WM_CTLCOLORSTATIC: {
        HDC dc = reinterpret_cast<HDC>(wParam);
        SetTextColor(dc, Foreground);
        SetBkColor(dc, Background);
        return reinterpret_cast<LRESULT>(backgroundBrush);
    }
    case WM_DRAWITEM: {
        const auto& item = *reinterpret_cast<DRAWITEMSTRUCT*>(lParam);
        if (item.CtlType == ODT_STATIC && item.CtlID == TitleField) {
            DrawTitle(item);
            return TRUE;
        }
        if (item.CtlType != ODT_BUTTON) break;
        DrawButton(item);
        return TRUE;
    }
    case WM_TIMER:
        if (wParam == HoverTimer) {
            POINT cursor{};
            int now = 0;
            if (GetForegroundWindow() == window && GetCursorPos(&cursor)) {
                HWND under = WindowFromPoint(cursor);
                if (under && GetParent(under) == window && IsWindowVisible(under) && IsButton(GetDlgCtrlID(under))) {
                    now = GetDlgCtrlID(under);
                }
            }
            if (now != hoveredButton) {
                const int before = hoveredButton;
                hoveredButton = now;
                if (before) InvalidateRect(GetDlgItem(window, before), nullptr, FALSE);
                if (now) InvalidateRect(GetDlgItem(window, now), nullptr, FALSE);
            }
            return 0;
        }
        if (wParam == PreloadTimer && preloadProcess) {
            const DWORD wait = WaitForSingleObject(preloadProcess, 0);
            if (wait != WAIT_TIMEOUT) {
                DWORD result = 1;
                const bool done = wait == WAIT_OBJECT_0 &&
                    GetExitCodeProcess(preloadProcess, &result) && result == 0;
                CloseHandle(preloadProcess);
                preloadProcess = nullptr;
                KillTimer(window, PreloadTimer);
                EnableWindow(GetDlgItem(window, PlayButton), TRUE);
                EnableWindow(GetDlgItem(window, PreloadButton), TRUE);
                SetDlgItemTextW(window, StatusField, done
                    ? L"Pré-carregamento concluído. Você já pode abrir o jogo."
                    : L"Pré-carregamento interrompido ou com erro. Você pode tentar novamente.");
            }
        }
        return 0;
    case GameEnded:
        StandbyOff();
        if (gameProcess) {
            CloseHandle(gameProcess);
            gameProcess = nullptr;
        }
        DestroyWindow(window);
        return 0;
    case WM_COMMAND:
        if (HIWORD(wParam) == CBN_SELCHANGE &&
            LOWORD(wParam) >= GraphicsFirst && LOWORD(wParam) < GraphicsFirst + ARRAYSIZE(Settings)) {
            SetPropW(reinterpret_cast<HWND>(lParam), L"Changed", reinterpret_cast<HANDLE>(1));
            return 0;
        }
        if (HIWORD(wParam) == CBN_SELCHANGE && LOWORD(wParam) == SaveProfileCombo) {
            try {
                wchar_t name[64]{};
                HWND combo = reinterpret_cast<HWND>(lParam);
                const auto selected = SendMessageW(combo, CB_GETCURSEL, 0, 0);
                if (selected > 0 && SendMessageW(combo, CB_GETLBTEXTLEN, selected, 0) < ARRAYSIZE(name)) {
                    SendMessageW(combo, CB_GETLBTEXT, selected, reinterpret_cast<LPARAM>(name));
                    if (SwitchProfile(window, name)) {
                        SetDlgItemTextW(window, StatusField, (std::wstring(L"Perfil de save: ") + name + L". Já pode abrir o jogo.").c_str());
                    }
                }
                FillProfiles(window);
            } catch (const std::exception&) {
                MessageBoxW(window, L"Não foi possível trocar o perfil de save.", L"ROCKSTCHE", MB_OK | MB_ICONERROR);
            }
            return 0;
        }
        if (HIWORD(wParam) != BN_CLICKED) {
            break;
        }
        try {
            if (LOWORD(wParam) == BrowseButton) {
                Browse(window);
            } else if (LOWORD(wParam) == PlayButton) {
                Launch(window, false);
            } else if (LOWORD(wParam) == PreloadButton) {
                Launch(window, true);
            } else if (LOWORD(wParam) == ImportSaveButton) {
                ImportSave(window);
            } else if (LOWORD(wParam) == NewProfileButton) {
                NewProfile(window);
            } else if (LOWORD(wParam) == SettingsButton || LOWORD(wParam) == BackButton) {
                ShowGraphics(window, LOWORD(wParam) == SettingsButton);
            }
        } catch (const std::exception&) {
            MessageBoxW(window, L"Não foi possível acessar os arquivos do jogo ou salvar as configurações.",
                        L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        }
        return 0;
    case WM_DESTROY:
        KillTimer(window, HoverTimer);
        if (preloadProcess) {
            KillTimer(window, PreloadTimer);
            CloseHandle(preloadProcess);
        }
        PostQuitMessage(0);
        return 0;
    }
    return DefWindowProcW(window, message, wParam, lParam);
}
}

int WINAPI wWinMain(HINSTANCE instance, HINSTANCE, PWSTR, int show)
{
    struct Apartment {
        const HRESULT result = CoInitializeEx(nullptr, COINIT_APARTMENTTHREADED);
        ~Apartment() { if (SUCCEEDED(result)) CoUninitialize(); }
    } apartment;
    Gdiplus::GdiplusStartupInput imageInput;
    ULONG_PTR imageToken = 0;
    if (Gdiplus::GdiplusStartup(&imageToken, &imageInput, nullptr) == Gdiplus::Ok) {
        try {
            const auto path = LauncherFolder() / L"rockstche-avatar.png";
            artwork = std::make_unique<Gdiplus::Image>(path.c_str());
        } catch (const std::exception&) {
            // The launcher also works without the optional artwork.
        }
    }
    backgroundBrush = CreateSolidBrush(Background);
    titleFont = CreateFontW(-43, 0, 0, 0, FW_BOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                            0, 0, CLEARTYPE_QUALITY, 0, L"Segoe UI");
    buttonFont = CreateFontW(-17, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                             0, 0, CLEARTYPE_QUALITY, 0, L"Segoe UI");
    WNDCLASSW windowClass{};
    windowClass.hInstance = instance;
    windowClass.lpfnWndProc = WindowProc;
    windowClass.lpszClassName = L"ScarlettLauncherWindow";
    windowClass.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    windowClass.hbrBackground = backgroundBrush;
    // The mark in the title bar and on the taskbar, when it lies beside the launcher.
    try {
        const auto mark = LauncherFolder() / L"rockstche-marca.ico";
        windowClass.hIcon = static_cast<HICON>(LoadImageW(nullptr, mark.c_str(), IMAGE_ICON, 0, 0, LR_LOADFROMFILE | LR_DEFAULTSIZE));
    } catch (const std::exception&) {}
    if (!RegisterClassW(&windowClass)) {
        return 1;
    }
    HWND window = CreateWindowW(windowClass.lpszClassName, L"ROCKSTCHE",
        WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
        CW_USEDEFAULT, CW_USEDEFAULT, 910, 558, nullptr, nullptr, instance, nullptr);
    if (!window) {
        return 1;
    }
    // A dark title bar in the launcher's colour (Windows 11; older ones ignore it).
    const BOOL dark = TRUE;
    DwmSetWindowAttribute(window, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
    const COLORREF caption = Background;
    DwmSetWindowAttribute(window, 35 /* DWMWA_CAPTION_COLOR */, &caption, sizeof caption);
    ShowWindow(window, show);
    MSG message{};
    while (GetMessageW(&message, nullptr, 0, 0) > 0) {
        if (!IsDialogMessageW(window, &message)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    artwork.reset();
    if (imageToken) Gdiplus::GdiplusShutdown(imageToken);
    DeleteObject(titleFont);
    DeleteObject(buttonFont);
    DeleteObject(backgroundBrush);
    return static_cast<int>(message.wParam);
}
