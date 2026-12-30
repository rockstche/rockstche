#define UNICODE
#define _UNICODE
#include <cmath>
#include <windows.h>
#include <shlobj.h>
#include <shellapi.h>
#include <tlhelp32.h>
#include <psapi.h>
#include <uxtheme.h>
#include <wrl/client.h>

#include <gdiplus.h>
#include <dwmapi.h>
#pragma comment(lib, "dwmapi.lib")
#pragma comment(lib, "uxtheme.lib")
#include <windowsx.h>
#include <urlmon.h>
#include <winhttp.h>
#include <wincrypt.h>
#include <bcrypt.h>
#include <softpub.h>
#include <wintrust.h>
#pragma comment(lib, "wintrust.lib")
#pragma comment(lib, "crypt32.lib")
#pragma comment(lib, "bcrypt.lib")
#pragma comment(lib, "urlmon.lib")
#pragma comment(lib, "advapi32.lib")
#include <dxgi.h>
#pragma comment(lib, "dxgi.lib")
#include <algorithm>
#include <atomic>
#include <cwctype>
#include <filesystem>
#include <fstream>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <vector>
#include "recomendado.h"
#include "sincronia.h"

namespace {
// Controls. Text, cards and panels are painted by the window itself
// ([`Paint`]); only what is clicked or chosen is a child window.
constexpr int PathField = 101;
constexpr int BrowseButton = 102;
constexpr int PlayButton = 103;
constexpr int PreloadButton = 104;
constexpr int LogsButton = 105;
constexpr int ImportSaveButton = 112;
constexpr int SaveProfileCombo = 115;
constexpr int NewProfileButton = 116;
constexpr int SavesFolderButton = 117;
constexpr int ProfilesCombo = 118;
constexpr int ErrorLogsButton = 119;
constexpr int VerifyButton = 120;
constexpr int ShaderDiskCombo = 121;
constexpr int ScanButton = 122;
constexpr int FetchAllButton = 123;
constexpr int UpdateButton = 124;
constexpr int AdviseButton = 125;
constexpr int AdviseHomeButton = 126; // the same, over the banner of "Jogar"
// The Componentes page's rows: one button each.
constexpr int PartFirst = 431;
constexpr int PartCount = 16;
// Tabs (Jogar, Configurações, Perfis, Componentes), the settings' sections, and the
// links of the play page's cards.
constexpr int TabFirst = 401;
constexpr int TabCount = 4;
constexpr int SideFirst = 411;
constexpr int SideCount = 8;
constexpr int FolderSection = 7; // Jogo e cache: rows of its own, not lists
constexpr int LinkProfiles = 421;
constexpr int LinkSettings = 422;
constexpr int LinkShaders = 423;
constexpr int LinkFolder = 424;
constexpr int GraphicsFirst = 200;
constexpr UINT_PTR PreloadTimer = 1;
constexpr UINT_PTR HoverTimer = 2;
HANDLE preloadProcess = nullptr;

constexpr wchar_t Version[] = L"v1.3.0";

// The ROCKSTCHE colours: dark blue-grey surfaces, the red-orange-amber of
// the mark for what matters.
constexpr COLORREF Background = RGB(11, 17, 23);
constexpr COLORREF BarBack = RGB(7, 11, 15);
constexpr COLORREF SideBack = RGB(13, 20, 27);
constexpr COLORREF StripBack = RGB(12, 18, 24);
constexpr COLORREF CardBack = RGB(16, 24, 32);
constexpr COLORREF FieldBack = RGB(20, 29, 38);
constexpr COLORREF LineColour = RGB(32, 44, 56);
constexpr COLORREF Foreground = RGB(224, 240, 247);
constexpr COLORREF Grey = RGB(138, 154, 168);
constexpr COLORREF Dim = RGB(96, 112, 126);
constexpr COLORREF Orange = RGB(255, 138, 69);
constexpr COLORREF Amber = RGB(255, 179, 71);
constexpr COLORREF Green = RGB(88, 214, 141);

// Layout of the client area (1180 x 690).
constexpr int ClientW = 1180;
constexpr int ClientH = 690;
constexpr int TopH = 56;
constexpr int BannerH = 380;
constexpr int AdviseHomeW = 290;
constexpr int AdviseHomeX = (ClientW - AdviseHomeW) / 2;
constexpr int AdviseHomeY = BannerH - 52; // under the name, from the banner's top
constexpr int BottomY = 600;
constexpr int SideW = 250;
// The rows of the settings' sections and of Componentes: what does not fit is scrolled to.
constexpr int RowsTop = TopH + 62;
constexpr int RowH = 76;
constexpr int RowsShown = 6;
constexpr int PartH = 59;
constexpr int PartsShown = 8;
constexpr int ListW = 330;
constexpr int ListX = ClientW - 36 - ListW;

HBRUSH backgroundBrush = nullptr;
HBRUSH fieldBrush = nullptr;
HFONT buttonFont = nullptr;
HFONT controlFont = nullptr;
std::unique_ptr<Gdiplus::Image> banner;
// The button under the mouse (0: none), looked at by `HoverTimer`.
int hoveredButton = 0;
// The page shown (0 Jogar, 1 Configurações, 2 Perfis, 3 Componentes) and the settings' section.
int currentPage = 0;
int currentSection = 0;
// The first row seen of each section, and of Componentes.
int sectionAt[SideCount]{};
int partsAt = 0;
// The line at the bottom: what happened last.
std::wstring statusText;
std::wstring statusTitle;
std::wstring gpuName;

void SetStatus(HWND window, const std::wstring& text, const std::wstring& title = {});
void GoTo(HWND window, int page, int section = -1);

// The page "Configurações": opcoes.h, written by opcoes.py from the engine's own list of
// options, so that a value the engine does not know cannot be here.
// `key`: the profile's line ("RTCHE_OPCAO_<key>": an option of F10's; "TECLAS:<key>": a line
// of the file of the mouse and the keys). `fresh`: new in this version. `usual`: the value
// one never chosen stands for; or `first`: the entry ahead of the options, which leaves the
// profile without the line (the engine's own value).
struct Choice { const wchar_t* label; const char* value; };
struct GraphicSetting {
    const wchar_t* label;
    const wchar_t* help;
    const char* key;
    int section;
    bool fresh;
    const char* usual;
    const wchar_t* first;
    const Choice* options;
    int count;
};
#include "opcoes.h"
constexpr int SettingCount = static_cast<int>(ARRAYSIZE(Settings));
static_assert(GraphicsFirst + SettingCount <= 350, "the lists' numbers run into the others");
const std::string KeysMark = "TECLAS:";

// What the lists hold now: the options, the monitors connected, and a value chosen in F10
// that the options do not have.
struct Entry { std::wstring label; std::string value; bool none = false; };
std::vector<Entry> Lists[SettingCount];

// `fresh`: (nearly) all of it is new, said beside its name and not at each row.
struct Section { const wchar_t* name; const wchar_t* title; const wchar_t* subtitle; bool fresh; };
constexpr Section Sections[SideCount] = {
    {L"Tela e saída", L"TELA E SAÍDA", L"Perfil do console, janela, monitor, FPS, HDR e painel F3", false},
    {L"Renderização", L"RENDERIZAÇÃO", L"Resolução, upscaler, geração de quadros e memória da placa", false},
    {L"Imagem", L"IMAGEM", L"Texturas, distância, reflexos, efeitos e filtros", true},
    {L"NVIDIA RTX", L"NVIDIA RTX", L"Reflex, Ray Reconstruction, geração DLSS e DLSS 5", true},
    {L"Controles", L"CONTROLES", L"Mouse, teclado, controle e DualSense", false},
    {L"Jogo e som", L"JOGO E SOM", L"Idioma, mod menu, primeira pessoa, som e clima", false},
    {L"Avançado", L"AVANÇADO", L"Ajustes finos. Na dúvida, deixe no padrão", true},
    {L"Jogo e cache", L"JOGO E CACHE", L"Pasta do jogo, shaders, registros, arquivos e disco dos shaders", false},
};
constexpr int FolderRows = 5;

// How many rows a section has.
constexpr int RowsOf(int section)
{
    int rows = section == FolderSection ? FolderRows : 0;
    for (const auto& setting : Settings) rows += setting.section == section;
    return rows;
}

// Where setting `i` lies among the rows of its section.
constexpr int SettingRow(int i)
{
    int row = 0;
    for (int k = 0; k < i; ++k) row += Settings[k].section == Settings[i].section;
    return row;
}

std::filesystem::path LauncherFolder()
{
    wchar_t path[32768]{};
    const DWORD size = GetModuleFileNameW(nullptr, path, ARRAYSIZE(path));
    if (!size || size >= ARRAYSIZE(path)) {
        throw std::runtime_error("launcher path unavailable");
    }
    return std::filesystem::path(path).parent_path();
}

// RTCHE_PERFIL_TESTE names another profile's folder, for a trial that must not
// touch the player's own.
std::filesystem::path TrialProfile()
{
    wchar_t path[MAX_PATH]{};
    const DWORD length = GetEnvironmentVariableW(L"RTCHE_PERFIL_TESTE", path, MAX_PATH);
    return length > 0 && length < MAX_PATH ? std::filesystem::path(path) : std::filesystem::path();
}

std::filesystem::path ProfileFolder()
{
    if (const auto trial = TrialProfile(); !trial.empty()) return trial;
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

// UTF-8 and Windows' own text.
std::string Utf8(const std::wstring& text)
{
    const int size = WideCharToMultiByte(CP_UTF8, 0, text.c_str(), static_cast<int>(text.size()), nullptr, 0, nullptr, nullptr);
    std::string out(size, '\0');
    WideCharToMultiByte(CP_UTF8, 0, text.c_str(), static_cast<int>(text.size()), out.data(), size, nullptr, nullptr);
    return out;
}

std::wstring Wide(const std::string& text)
{
    const int size = MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0);
    std::wstring out(size, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), out.data(), size);
    return out;
}

// A text file's lines; none without the file. One that is there and does not open is an
// error: written back, it would be lost.
std::vector<std::string> LinesOf(const std::filesystem::path& path)
{
    std::vector<std::string> lines;
    std::error_code error;
    if (!std::filesystem::exists(path, error)) return lines;
    std::ifstream input(path, std::ios::binary);
    if (!input) throw std::runtime_error("file unreadable");
    for (std::string line; std::getline(input, line);) {
        if (!line.empty() && line.back() == '\r') line.pop_back();
        lines.push_back(line);
    }
    if (input.bad()) throw std::runtime_error("file read failed");
    return lines;
}

void WriteLines(const std::filesystem::path& path, const std::vector<std::string>& lines, const char* end)
{
    std::filesystem::create_directories(path.parent_path());
    wchar_t temporary[MAX_PATH]{};
    if (!GetTempFileNameW(path.parent_path().c_str(), L"rec", 0, temporary)) throw std::runtime_error("temporary file unavailable");
    std::ofstream output(temporary, std::ios::binary | std::ios::trunc);
    for (const auto& line : lines) output << line << end;
    output.close();
    if (!output || !MoveFileExW(temporary, path.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
        DeleteFileW(temporary);
        throw std::runtime_error("settings save failed");
    }
}

std::string Trimmed(const std::string& text)
{
    const auto first = text.find_first_not_of(" \t\r");
    return first == std::string::npos ? std::string() : text.substr(first, text.find_last_not_of(" \t\r") - first + 1);
}

// The mouse and the keys (teclas.ini, which the engine reads and its F10 writes too):
// "Key = Value", "# comment".
std::filesystem::path KeysFile() { return ProfileFolder() / L"teclas.ini"; }

bool IsKeyLine(const std::string& line, const std::string& key)
{
    const auto code = line.substr(0, line.find('#'));
    const auto equals = code.find('=');
    if (equals == std::string::npos) return false;
    const auto name = Trimmed(code.substr(0, equals));
    return _stricmp(name.c_str(), key.c_str()) == 0 || (key == "AimSensitivity" && _stricmp(name.c_str(), "MouseSensitivity") == 0);
}

std::string KeysValue(const std::string& key)
{
    std::string value;
    for (const auto& line : LinesOf(KeysFile())) {
        if (IsKeyLine(line, key)) value = Trimmed(line.substr(line.find('=') + 1, line.find('#') - line.find('=') - 1));
    }
    return value;
}

// A file not made yet starts with the engine's usual keys (teclas-padrao.ini, beside the
// launcher); without those too, the engine adds them itself.
void SetKeys(const sincronia::Values& values)
{
    auto lines = LinesOf(KeysFile());
    if (lines.empty()) lines = LinesOf(LauncherFolder() / L"teclas-padrao.ini");
    if (!lines.empty() && lines[0].rfind("\xEF\xBB\xBF", 0) == 0) lines[0].erase(0, 3);
    for (const auto& [key, value] : values) {
        const std::string said = key + " = " + value;
        std::vector<std::string> now;
        bool put = false;
        for (const auto& line : lines) {
            if (!IsKeyLine(line, key)) {
                now.push_back(line);
            } else if (!put) {
                now.push_back(said);
                put = true;
            }
        }
        if (!put) now.insert(now.begin(), said);
        lines = std::move(now);
    }
    WriteLines(KeysFile(), lines, "\r\n");
}

// Writes the settings chosen since the last call to the profile: a value
// replaces its line, the first entry ("Padrão") takes the line away.
void SaveGraphics(HWND window, const std::filesystem::path& folder)
{
    sincronia::Values changes, keys;
    for (int i = 0; i < SettingCount; ++i) {
        HWND combo = GetDlgItem(window, GraphicsFirst + i);
        if (!GetPropW(combo, L"Changed")) continue;
        const auto selected = SendMessageW(combo, CB_GETCURSEL, 0, 0);
        if (selected < 0 || static_cast<size_t>(selected) >= Lists[i].size()) continue;
        const auto& entry = Lists[i][static_cast<size_t>(selected)];
        const std::string key = Settings[i].key;
        if (key.rfind(KeysMark, 0) == 0) {
            keys[key.substr(KeysMark.size())] = entry.value;
        } else {
            // (An option of F10's at its own value needs no line.)
            const bool usual = Settings[i].usual && key.rfind(sincronia::Line, 0) == 0 && entry.value == Settings[i].usual;
            changes[key] = entry.none || usual ? std::string() : entry.value;
        }
    }
    if (!changes.empty()) {
        const auto profile = folder / L"scarlett-pc-settings.txt";
        const auto old = LinesOf(profile);
        auto lines = sincronia::Read(old);
        for (const auto& [key, value] : changes) {
            if (value.empty()) lines.erase(key);
            else lines[key] = value;
        }
        if (const auto now = sincronia::Rewrite(old, lines); now != old) WriteLines(profile, now, "\r\n");
    }
    if (!keys.empty()) SetKeys(keys);
    for (int i = 0; i < SettingCount; ++i) RemovePropW(GetDlgItem(window, GraphicsFirst + i), L"Changed");
}

HWND AddControl(HWND parent, const wchar_t* type, const wchar_t* text, DWORD style,
                int x, int y, int width, int height, int id = 0)
{
    HWND control = CreateWindowExW(0, type, text, WS_CHILD | WS_VISIBLE | style,
        x, y, width, height, parent, reinterpret_cast<HMENU>(static_cast<INT_PTR>(id)),
        GetModuleHandleW(nullptr), nullptr);
    SendMessageW(control, WM_SETFONT, reinterpret_cast<WPARAM>(controlFont ? controlFont : GetStockObject(DEFAULT_GUI_FONT)), TRUE);
    return control;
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

// A line of the profile (KEY=VALUE, the last one counts), or "".
std::string ProfileValue(const std::string& key)
{
    std::ifstream input(ProfileFolder() / L"scarlett-pc-settings.txt", std::ios::binary);
    std::string value;
    for (std::string line; std::getline(input, line);) {
        if (!line.empty() && line.back() == '\r') line.pop_back();
        if (IsSettingLine(line, key)) value = line.substr(key.size() + 1);
    }
    return value;
}

// Sets (or, with "", takes away) a line of the profile.
void SetProfileValue(const std::string& key, const std::string& value)
{
    const auto folder = ProfileFolder();
    const auto profile = folder / L"scarlett-pc-settings.txt";
    std::string contents;
    {
        std::ifstream input(profile, std::ios::binary);
        for (std::string line; std::getline(input, line);) {
            if (!line.empty() && line.back() == '\r') line.pop_back();
            if (!IsSettingLine(line, key)) contents += line + "\r\n";
        }
    }
    if (!value.empty()) contents += key + "=" + value + "\r\n";
    std::filesystem::create_directories(folder);
    wchar_t temporary[MAX_PATH]{};
    if (!GetTempFileNameW(folder.c_str(), L"set", 0, temporary)) {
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

std::filesystem::path TitleFolder();
bool RtxCard();

// F10's options (the engine writes them), and which of the launcher's choices the engine
// gave them last.
std::filesystem::path GameMenuFile() { return TitleFolder() / L"rockstche.ini"; }
std::filesystem::path GivenFile() { return TitleFolder() / L"launcher-escolhas.txt"; }

// The key and the value of a line of F10's file ("key = value", "; comment").
bool GameMenuLine(const std::string& line, std::string& key, std::string& value)
{
    const std::string whole = Trimmed(line);
    const auto equals = whole.find('=');
    if (whole.empty() || whole[0] == ';' || whole[0] == '#' || whole[0] == '[' || equals == std::string::npos) return false;
    key = Trimmed(whole.substr(0, equals));
    value = Trimmed(whole.substr(equals + 1, whole.find_first_of(";#", equals) - equals - 1));
    return true;
}

// The values of a list of the page.
std::vector<std::string> ValuesOf(const GraphicSetting& setting)
{
    std::vector<std::string> values;
    for (int k = 0; k < setting.count; ++k) values.push_back(setting.options[k].value);
    return values;
}

// What F10 changed in the game and the launcher's own lines are one choice (sincronia.h):
// each opening of the launcher takes the game's changes into its lines, and the lines of
// older versions into those of now.
void TakeGameChoices()
{
    const auto profile = ProfileFolder() / L"scarlett-pc-settings.txt";
    const auto old = LinesOf(profile);
    auto lines = sincronia::Read(old);
    std::vector<sincronia::Option> options;
    std::vector<std::string> sizes;
    for (const auto& setting : Settings) {
        const std::string key = setting.key, usual = setting.usual ? setting.usual : "";
        if (key == "RTCHE_RESOLUCAO") sizes = ValuesOf(setting);
        if (key.rfind(sincronia::Line, 0) == 0) options.push_back({key.substr(sincronia::Line.size()), usual, ValuesOf(setting)});
        if (key.rfind(KeysMark, 0) == 0) options.push_back({key.substr(KeysMark.size()), usual, ValuesOf(setting)});
    }
    const auto menu = LinesOf(GameMenuFile());
    sincronia::Values game, keys;
    std::string key, value;
    for (const auto& line : menu) {
        if (GameMenuLine(line, key, value)) game[key] = value;
    }
    const auto panel = sincronia::Of(game, "perf_overlay");
    sincronia::TakeOlder(lines, sizes, options, !panel.empty() && panel != "off" && panel != "default", keys);
    const auto givenLines = LinesOf(GivenFile());
    auto given = sincronia::Read(givenLines);
    if (!menu.empty()) sincronia::TakeF10(lines, game, given, options, RtxCard());
    // The lines first: stopped between the two, the engine only gives F10 its own choice.
    if (const auto now = sincronia::Rewrite(old, lines); now != old) WriteLines(profile, now, "\r\n");
    if (menu.empty()) {
        // F10's file was taken away: the engine is to give the launcher's choices again.
        std::error_code error;
        std::filesystem::remove(GivenFile(), error);
    } else if (const auto now = sincronia::Rewrite(givenLines, given); now != givenLines) {
        WriteLines(GivenFile(), now, "\n");
    }
    for (auto at = keys.begin(); at != keys.end();) at = KeysValue(at->first).empty() ? std::next(at) : keys.erase(at);
    if (!keys.empty()) SetKeys(keys);
}

// Where the engine keeps the shaders it made (with the pipelines and the
// DirectStorage store): RTCHE_SHADERS_DISCO=<letter> in the profile puts
// them in <letter>:\ROCKSTCHE-shaders; none, in the profile folder.
constexpr char ShaderDiskKey[] = "RTCHE_SHADERS_DISCO";

std::filesystem::path ShaderFolder(const std::string& disk)
{
    if (disk.empty()) {
        // A trial's profile takes the shaders already made.
        wchar_t made[MAX_PATH]{};
        const DWORD length = GetEnvironmentVariableW(L"ROCKSTCHE_CACHE_DIR", made, MAX_PATH);
        if (!TrialProfile().empty() && length > 0 && length < MAX_PATH) return made;
        return ProfileFolder() / L"cache-rtche";
    }
    return std::filesystem::path(std::wstring(1, static_cast<wchar_t>(disk[0])) + L":\\ROCKSTCHE-shaders");
}

// The PC's fixed disks other than Windows' own, with their free space.
struct Disk { wchar_t letter; unsigned long long freeGB; };
std::vector<Disk> OtherDisks()
{
    std::vector<Disk> disks;
    wchar_t system = 0;
    try { system = static_cast<wchar_t>(towupper(ProfileFolder().wstring()[0])); } catch (const std::exception&) {}
    const DWORD mask = GetLogicalDrives();
    for (int i = 0; i < 26; ++i) {
        if (!(mask & (1u << i))) continue;
        const wchar_t letter = static_cast<wchar_t>(L'A' + i);
        if (letter == system) continue;
        const std::wstring root = std::wstring(1, letter) + L":\\";
        if (GetDriveTypeW(root.c_str()) != DRIVE_FIXED) continue;
        ULARGE_INTEGER free{};
        if (!GetDiskFreeSpaceExW(root.c_str(), &free, nullptr, nullptr)) continue;
        disks.push_back({letter, free.QuadPart >> 30});
    }
    return disks;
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
// and their memory is trimmed (and every other program of the session's, again each minute) (it comes back from the page file when they
// are used). Nothing is closed. Everything is put back when the game exits.
// Never touched: Windows itself, Explorer, the antivirus, Claude.
constexpr UINT GameEnded = WM_APP + 1;

// Updates. At start, the latest release on GitHub (its public list of
// versions: nothing about the player is sent) is compared with versao.txt
// beside the launcher. Nothing is installed or asked by itself: the button
// "Atualizar jogo" says whether there is a newer one, and a click on it takes
// it. Its small update zip
// (rockstche-atualizacao-v<version>.zip: only what changes between versions)
// is downloaded and unpacked over this folder by a script that waits for the
// launcher to close and then opens it again. Saves, profiles and settings live
// in %LOCALAPPDATA% and stay as they are.
constexpr UINT UpdateFound = WM_APP + 2;
struct UpdateInfo { std::wstring version; std::wstring url; };
// No newer version (wParam 1), or no answer (0).
constexpr UINT UpdateNone = WM_APP + 24;
// What the update button says ([`ShowUpdateState`]).
enum class UpdateState { Checking, Current, Available, Unknown, Downloading };
UpdateState updateState = UpdateState::Checking;
// The version and package of UpdateState::Available.
UpdateInfo updateInfo;
// A click asked for the check (it answers with a status line).
bool updateAsked = false;
// The project's stars on GitHub (shown in the top bar; -1: not known yet),
// and the window asking for one (`ShowStarAsk`).
constexpr UINT StarsFound = WM_APP + 3;
constexpr UINT AskStar = WM_APP + 4;
constexpr int StarYesButton = 350;
constexpr wchar_t RepoUrl[] = L"https://github.com/rockstche/rockstche";
int githubStars = -1;
// Where the top bar shows them (a click there opens the page).
Gdiplus::RectF starsBox;
std::wstring StarsText(int stars)
{
    return L"★ " + std::to_wstring(stars) + (stars == 1 ? L" estrela" : L" estrelas");
}
// The package's version (versao.txt), shown in the top bar.
std::wstring appVersion;

std::vector<int> VersionParts(const std::wstring& version)
{
    std::vector<int> parts;
    int value = -1;
    for (wchar_t c : version) {
        if (c >= L'0' && c <= L'9') {
            value = (value < 0 ? 0 : value * 10) + (c - L'0');
        } else if (c == L'.' && value >= 0) {
            parts.push_back(value);
            value = -1;
        } else if (c != L'v' && c != L'V') {
            break;
        }
    }
    if (value >= 0) parts.push_back(value);
    return parts;
}

// The JSON string value after `"key":`, or empty.
std::wstring JsonValue(const std::string& text, const std::string& key, size_t from = 0)
{
    const auto at = text.find("\"" + key + "\"", from);
    if (at == std::string::npos) return {};
    const auto open = text.find('"', text.find(':', at) + 1);
    const auto close = open == std::string::npos ? open : text.find('"', open + 1);
    if (close == std::string::npos) return {};
    return std::wstring(text.begin() + open + 1, text.begin() + close);
}

// What github.com answers a request for a page's headers: the status (0: no
// answer) and, of a redirect (not followed), where to. Its pages have no
// limit of requests per address, as its API has (60 an hour, shared by all
// of an internet provider's clients behind one address).
HINTERNET HttpSession(int answerMs)
{
    const HINTERNET session = WinHttpOpen(L"ROCKSTCHE", WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                                          WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0);
    if (!session) return nullptr;
    WinHttpSetTimeouts(session, 10000, 10000, 10000, answerMs);
    // (Asked for by name: an old Windows setting may leave TLS 1.2 out.)
    DWORD protocols = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
    if (!WinHttpSetOption(session, WINHTTP_OPTION_SECURE_PROTOCOLS, &protocols, sizeof(protocols))) {
        protocols = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2;
        WinHttpSetOption(session, WINHTTP_OPTION_SECURE_PROTOCOLS, &protocols, sizeof(protocols));
    }
    return session;
}

DWORD GitHubHead(const std::wstring& path, std::wstring& location)
{
    location.clear();
    DWORD status = 0;
    const HINTERNET session = HttpSession(15000);
    if (!session) return 0;
    const HINTERNET host = WinHttpConnect(session, L"github.com", INTERNET_DEFAULT_HTTPS_PORT, 0);
    const HINTERNET request = host ? WinHttpOpenRequest(host, L"HEAD", path.c_str(), nullptr, WINHTTP_NO_REFERER,
                                                        WINHTTP_DEFAULT_ACCEPT_TYPES,
                                                        WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH)
                                   : nullptr;
    if (request) {
        DWORD off = WINHTTP_DISABLE_REDIRECTS;
        WinHttpSetOption(request, WINHTTP_OPTION_DISABLE_FEATURE, &off, sizeof(off));
        if (WinHttpSendRequest(request, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) &&
            WinHttpReceiveResponse(request, nullptr)) {
            DWORD size = sizeof(status);
            WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                                WINHTTP_HEADER_NAME_BY_INDEX, &status, &size, WINHTTP_NO_HEADER_INDEX);
            wchar_t to[2048]{};
            size = sizeof(to) - sizeof(wchar_t);
            if (WinHttpQueryHeaders(request, WINHTTP_QUERY_LOCATION, WINHTTP_HEADER_NAME_BY_INDEX, to, &size,
                                    WINHTTP_NO_HEADER_INDEX)) {
                location = to;
            }
        }
        WinHttpCloseHandle(request);
    }
    if (host) WinHttpCloseHandle(host);
    WinHttpCloseHandle(session);
    return status;
}

// The latest release's tag, from where its page leads; empty without an answer.
std::wstring LatestTagOfPage()
{
    std::wstring to;
    GitHubHead(L"/rockstche/rockstche/releases/latest", to);
    const std::wstring mark = L"/releases/tag/";
    const auto at = to.find(mark);
    std::wstring tag = at == std::wstring::npos ? std::wstring() : to.substr(at + mark.size());
    // (It goes into an address: a version's letters only.)
    const bool plain = tag.size() < 32 && tag.find_first_not_of(L"vV0123456789.") == std::wstring::npos;
    return plain && !VersionParts(tag).empty() ? tag : std::wstring();
}

// The stars: the repository's public page of facts.
void LookForStars(HWND window, const std::filesystem::path& temp)
{
    const auto repo = temp / L"rockstche-repo.json";
    const std::wstring url = L"https://api.github.com/repos/rockstche/rockstche?t=" + std::to_wstring(GetTickCount64());
    if (FAILED(URLDownloadToFileW(nullptr, url.c_str(), repo.c_str(), 0, nullptr))) return;
    std::ifstream input(repo, std::ios::binary);
    const std::string text((std::istreambuf_iterator<char>(input)), std::istreambuf_iterator<char>());
    input.close();
    DeleteFileW(repo.c_str());
    const auto at = text.find("\"stargazers_count\"");
    if (at == std::string::npos) return;
    const auto digits = text.find_first_of("0123456789", text.find(':', at));
    if (digits == std::string::npos) return;
    PostMessageW(window, StarsFound, static_cast<WPARAM>(std::strtoul(text.c_str() + digits, nullptr, 10)), 0);
}

void LookForUpdate(HWND window, const std::filesystem::path& temp)
{
    std::wstring local;
    {
        std::ifstream file(LauncherFolder() / L"versao.txt", std::ios::binary);
        std::string line;
        std::getline(file, line);
        // (Saved again by a text editor, it may begin with a mark.)
        if (line.rfind("\xEF\xBB\xBF", 0) == 0) line.erase(0, 3);
        local.assign(line.begin(), line.end());
    }
    // Without the file every version is newer: the update puts it back.
    const auto mine = VersionParts(local);
    const auto shown = [](const std::wstring& tag) {
        return tag.size() > 1 && (tag[0] == L'v' || tag[0] == L'V') ? tag.substr(1) : tag;
    };
    // First the page of the latest version, which has no limit of requests.
    if (const std::wstring tag = LatestTagOfPage(); !tag.empty()) {
        if (!(mine < VersionParts(tag))) {
            PostMessageW(window, UpdateNone, 1, 0);
            return;
        }
        const std::wstring package = L"/rockstche/rockstche/releases/download/" + tag + L"/rockstche-atualizacao-" + tag + L".zip";
        std::wstring to;
        const DWORD status = GitHubHead(package, to);
        if (status == 200 || (status >= 300 && status < 400)) {
            PostMessageW(window, UpdateFound, 0,
                         reinterpret_cast<LPARAM>(new UpdateInfo{shown(tag), L"https://github.com" + package}));
            return;
        }
    }
    // Else GitHub's API.
    const auto json = temp / L"rockstche-versoes.json";
    // A fresh answer each time (the query keeps a cached one from being used).
    const std::wstring url = L"https://api.github.com/repos/rockstche/rockstche/releases/latest?t=" +
                             std::to_wstring(GetTickCount64());
    if (FAILED(URLDownloadToFileW(nullptr, url.c_str(), json.c_str(), 0, nullptr))) {
        PostMessageW(window, UpdateNone, 0, 0);
        return;
    }
    std::ifstream input(json, std::ios::binary);
    const std::string text((std::istreambuf_iterator<char>(input)), std::istreambuf_iterator<char>());
    input.close();
    DeleteFileW(json.c_str());
    const std::wstring remote = JsonValue(text, "tag_name");
    if (VersionParts(remote).empty() || !(mine < VersionParts(remote))) {
        PostMessageW(window, UpdateNone, VersionParts(remote).empty() ? 0 : 1, 0);
        return;
    }
    for (size_t at = text.find("\"browser_download_url\""); at != std::string::npos;
         at = text.find("\"browser_download_url\"", at + 1)) {
        const std::wstring asset = JsonValue(text, "browser_download_url", at);
        if (asset.find(L"rockstche-atualizacao-") != std::wstring::npos) {
            PostMessageW(window, UpdateFound, 0, reinterpret_cast<LPARAM>(new UpdateInfo{shown(remote), asset}));
            return;
        }
    }
    // A newer version with no update package (yet).
    PostMessageW(window, UpdateNone, 0, 0);
}

DWORD WINAPI CheckForUpdate(LPVOID parameter)
{
    const HWND window = static_cast<HWND>(parameter);
    wchar_t temp[MAX_PATH]{};
    GetTempPathW(MAX_PATH, temp);
    LookForUpdate(window, temp);
    // After it: the stars never keep the version from being seen.
    LookForStars(window, temp);
    return 0;
}

bool VictoryIsRunning();
void SetStatus(HWND window, const std::wstring& text, const std::wstring& title);

// Asked, downloads the update on a thread of its own (the window keeps
// answering and shows the percent) and hands it to a script that unpacks it
// once the launcher has closed (a running program's files cannot be replaced).
constexpr UINT UpdateProgress = WM_APP + 7;
// The update's notice (aviso-atualizacao.txt beside the launcher), once per version.
constexpr UINT ShowUpdateNotice = WM_APP + 20;
constexpr const char* NoticeSeenKey = "RTCHE_AVISO_VISTO";
constexpr UINT UpdateDownloaded = WM_APP + 8;
struct UpdateJob { HWND window; UpdateInfo info; std::filesystem::path zip; };

// Reports the download's percent to the window, once per whole percent.
class DownloadProgress final : public IBindStatusCallback {
public:
    explicit DownloadProgress(HWND window, UINT message = UpdateProgress) : window_(window), message_(message) {}
    HRESULT STDMETHODCALLTYPE QueryInterface(REFIID id, void** out) override
    {
        if (id == IID_IUnknown || id == IID_IBindStatusCallback) {
            *out = static_cast<IBindStatusCallback*>(this);
            AddRef();
            return S_OK;
        }
        *out = nullptr;
        return E_NOINTERFACE;
    }
    ULONG STDMETHODCALLTYPE AddRef() override { return 2; }
    ULONG STDMETHODCALLTYPE Release() override { return 1; }
    HRESULT STDMETHODCALLTYPE OnStartBinding(DWORD, IBinding*) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE GetPriority(LONG*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE OnLowResource(DWORD) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnProgress(ULONG done, ULONG total, ULONG, LPCWSTR) override
    {
        if (total > 0) {
            const int percent = static_cast<int>((static_cast<unsigned long long>(done) * 100) / total);
            if (percent != last_) {
                last_ = percent;
                PostMessageW(window_, message_, static_cast<WPARAM>(percent), 0);
            }
        }
        return S_OK;
    }
    HRESULT STDMETHODCALLTYPE OnStopBinding(HRESULT, LPCWSTR) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE GetBindInfo(DWORD*, BINDINFO*) override { return E_NOTIMPL; }
    HRESULT STDMETHODCALLTYPE OnDataAvailable(DWORD, DWORD, FORMATETC*, STGMEDIUM*) override { return S_OK; }
    HRESULT STDMETHODCALLTYPE OnObjectAvailable(REFIID, IUnknown*) override { return S_OK; }
private:
    HWND window_;
    UINT message_;
    int last_ = -1;
};

DWORD WINAPI DownloadUpdate(LPVOID parameter)
{
    auto* job = static_cast<UpdateJob*>(parameter);
    DownloadProgress progress(job->window);
    const bool ok = SUCCEEDED(URLDownloadToFileW(nullptr, job->info.url.c_str(), job->zip.c_str(), 0, &progress));
    PostMessageW(job->window, UpdateDownloaded, ok ? 1 : 0, reinterpret_cast<LPARAM>(job));
    return 0;
}

bool UpdateDownloading = false;

// The update button says where things stand; while it works it cannot be clicked.
void ShowUpdateState(HWND window, UpdateState state, int percent = -1)
{
    updateState = state;
    std::wstring label;
    switch (state) {
    case UpdateState::Checking: label = L"Procurando..."; break;
    case UpdateState::Current: label = L"Jogo atualizado"; break;
    case UpdateState::Available: label = L"Atualizar jogo (" + updateInfo.version + L")"; break;
    case UpdateState::Unknown: label = L"Verificar atualização"; break;
    case UpdateState::Downloading: label = percent < 0 ? L"Baixando..." : L"Baixando " + std::to_wstring(percent) + L"%"; break;
    }
    HWND button = GetDlgItem(window, UpdateButton);
    SetWindowTextW(button, label.c_str());
    EnableWindow(button, state != UpdateState::Checking && state != UpdateState::Downloading);
    InvalidateRect(button, nullptr, FALSE);
}

// Looks for a newer version, on a thread of its own.
void StartUpdateCheck(HWND window)
{
    ShowUpdateState(window, UpdateState::Checking);
    if (HANDLE check = CreateThread(nullptr, 0, CheckForUpdate, window, 0, nullptr)) CloseHandle(check);
    else ShowUpdateState(window, UpdateState::Unknown);
}

// A click on the button took the update: said once what it brings, then done.
void ApplyUpdate(HWND window, const UpdateInfo& info)
{
    if (UpdateDownloading) return;
    const std::wstring ask = L"Atualizar o ROCKSTCHE " + (appVersion.empty() ? std::wstring() : L"de " + appVersion + L" ") +
        L"para " + info.version + L"?\n\n"
        L"Baixa só o que mudou e o launcher abre de novo sozinho. Saves, perfis e configurações ficam como estão.\n\n"
        L"Depois de atualizar, os shaders podem precisar ser preparados de novo, e isso pode demorar. "
        L"Se o jogo está rodando bem, você pode ficar na versão atual e atualizar quando quiser.";
    if (MessageBoxW(window, ask.c_str(), L"ROCKSTCHE - atualização", MB_YESNO | MB_ICONQUESTION) != IDYES) return;
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Feche o jogo antes de atualizar.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        return;
    }
    SetStatus(window, L"Baixando a atualização " + info.version + L"... (o launcher continua respondendo)", {});
    wchar_t temp[MAX_PATH]{};
    GetTempPathW(MAX_PATH, temp);
    auto* job = new UpdateJob{window, info, std::filesystem::path(temp) / L"rockstche-atualizacao.zip"};
    DeleteFileW(job->zip.c_str());
    UpdateDownloading = true;
    ShowUpdateState(window, UpdateState::Downloading);
    if (HANDLE thread = CreateThread(nullptr, 0, DownloadUpdate, job, 0, nullptr)) {
        CloseHandle(thread);
    } else {
        UpdateDownloading = false;
        ShowUpdateState(window, UpdateState::Available);
        delete job;
        SetStatus(window, L"A atualização não foi baixada.", {});
    }
}

// The download's end, on the window's thread: the script that unpacks it.
void FinishUpdate(HWND window, bool downloaded, std::unique_ptr<UpdateJob> job)
{
    UpdateDownloading = false;
    ShowUpdateState(window, UpdateState::Available);
    if (!downloaded) {
        MessageBoxW(window, L"Não consegui baixar a atualização. Confira a internet e clique em Atualizar de novo.",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        SetStatus(window, L"A atualização não foi baixada.", {});
        return;
    }
    while (VictoryIsRunning()) {
        if (MessageBoxW(window, L"A atualização foi baixada. Feche o jogo e clique em OK para instalar.",
                        L"ROCKSTCHE", MB_OKCANCEL | MB_ICONINFORMATION) != IDOK) {
            SetStatus(window, L"Atualização não instalada: feche o jogo e clique em Atualizar de novo.", {});
            return;
        }
    }
    SetStatus(window, L"Instalando a atualização " + job->info.version + L"...", {});
    wchar_t temp[MAX_PATH]{};
    GetTempPathW(MAX_PATH, temp);
    const auto& zip = job->zip;
    const auto folder = LauncherFolder();
    const auto script = std::filesystem::path(temp) / L"rockstche-atualizar.cmd";
    const std::wstring pid = std::to_wstring(GetCurrentProcessId());
    const std::wstring body =
        L"@echo off\r\nchcp 65001 >nul\r\n"
        L":espera\r\ntasklist /FI \"PID eq " + pid + L"\" | find \"" + pid + L"\" >nul && (timeout /t 1 /nobreak >nul & goto espera)\r\n"
        // Windows' own tar by its path: another one before it in PATH (Git's) takes
        // "C:" for a computer's name and unpacks nothing.
        // Up to five times: a file just closed, or looked at by an antivirus, is
        // free a few seconds later. Failing all the same, the launcher says so as
        // it opens and puts the package right (atualizacao-falhou.txt).
        L"set vez=0\r\n:instala\r\nset /a vez+=1\r\n"
        L"\"%SystemRoot%\\System32\\tar.exe\" -xf \"" + zip.wstring() + L"\" -C \"" + folder.wstring() + L"\"\r\n"
        L"if not errorlevel 1 goto pronto\r\n"
        L"if %vez% LSS 5 (ping -n 4 127.0.0.1 >nul & goto instala)\r\n"
        L"echo A atualizacao falhou: baixe o pacote completo no GitHub. > \"" +
        (folder / L"atualizacao-falhou.txt").wstring() + L"\"\r\n:pronto\r\n"
        L"start \"\" \"" + (folder / L"ROCKSTCHE.exe").wstring() + L"\"\r\n";
    {
        std::ofstream out(script, std::ios::binary | std::ios::trunc);
        out << Utf8(body);
    }
    std::wstring command = L"cmd.exe /d /c \"\"" + script.wstring() + L"\"\"";
    STARTUPINFOW startup{sizeof(startup)};
    PROCESS_INFORMATION process{};
    if (!CreateProcessW(nullptr, command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr,
                        temp, &startup, &process)) {
        MessageBoxW(window, L"Não consegui começar a atualização.", L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        return;
    }
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);
    DestroyWindow(window);
}

// File check (Configurações → Jogo e cache → Verificar arquivos). arquivos.txt,
// written by the publishing script, lists the package's files with their sizes
// ("size|path"). What is missing or of another size is put back from this
// version's full zip on GitHub; nothing else is touched.
constexpr UINT VerifyDone = WM_APP + 5;
struct PackageFile { std::wstring path; unsigned long long size; };
// `step`: both at once, or (Componentes) the download and then the files put in
// place, each at its own click.
enum class RepairStep { Both, Download, Install };
struct VerifyJob { HWND window; std::wstring version; std::vector<std::wstring> missing; RepairStep step = RepairStep::Both; };
// What is being downloaded now, for the line at the bottom; `packageBusy`: the package is
// being downloaded or put in place.
std::wstring partDownloading;
bool packageBusy = false;
constexpr UINT PackageDownloaded = WM_APP + 22;
constexpr UINT PartProgress = WM_APP + 23;

std::vector<PackageFile> PackageList()
{
    std::vector<PackageFile> files;
    std::ifstream input(LauncherFolder() / L"arquivos.txt", std::ios::binary);
    std::string line;
    while (std::getline(input, line)) {
        if (!line.empty() && line.back() == '\r') line.pop_back();
        const auto bar = line.find('|');
        if (bar == std::string::npos || bar + 1 >= line.size()) continue;
        const std::string name = line.substr(bar + 1);
        const int count = MultiByteToWideChar(CP_UTF8, 0, name.c_str(), static_cast<int>(name.size()), nullptr, 0);
        std::wstring wide(count, L'\0');
        MultiByteToWideChar(CP_UTF8, 0, name.c_str(), static_cast<int>(name.size()), wide.data(), count);
        files.push_back({wide, std::strtoull(line.c_str(), nullptr, 10)});
    }
    if (files.empty()) {
        // No list (an older package): what the engine cannot start without.
        // arquivos.txt itself too: without it the package is incomplete (a
        // download of only part of it), and the repair puts back all of it.
        for (const wchar_t* name : {L"ROCKSTCHE-motor.exe", L"D3D12\\D3D12Core.dll", L"D3D12\\d3d12SDKLayers.dll",
                                    L"msvcp140.dll", L"vcruntime140.dll", L"vcruntime140_1.dll", L"versao.txt", L"arquivos.txt"}) {
            files.push_back({name, 0});
        }
    }
    return files;
}

std::vector<std::wstring> MissingFiles(size_t* total)
{
    std::vector<std::wstring> missing;
    const auto folder = LauncherFolder();
    const auto files = PackageList();
    if (total) *total = files.size();
    for (const auto& file : files) {
        std::error_code error;
        const auto size = std::filesystem::file_size(folder / file.path, error);
        if (error || (file.size && size != file.size)) missing.push_back(file.path);
    }
    return missing;
}

DWORD WINAPI RepairFiles(LPVOID parameter)
{
    std::unique_ptr<VerifyJob> job(static_cast<VerifyJob*>(parameter));
    wchar_t temp[MAX_PATH]{};
    GetTempPathW(MAX_PATH, temp);
    const auto zip = std::filesystem::path(temp) / (job->step == RepairStep::Both ? L"rockstche-verificar.zip" : L"rockstche-componentes.zip");
    const auto unpacked = std::filesystem::path(temp) / L"rockstche-verificar";
    std::error_code error;
    std::filesystem::remove_all(unpacked, error);
    std::filesystem::create_directories(unpacked, error);
    if (job->step != RepairStep::Install) DeleteFileW(zip.c_str());
    auto* result = new std::wstring;
    DownloadProgress progress(job->window, PartProgress);
    // No versao.txt (a download of only part of the package): the newest
    // version on GitHub.
    if (job->version.empty()) {
        job->version = LatestTagOfPage();
        if (!job->version.empty() && (job->version[0] == L'v' || job->version[0] == L'V')) job->version.erase(0, 1);
    }
    if (job->version.empty()) {
        const auto json = std::filesystem::path(temp) / L"rockstche-verificar.json";
        const std::wstring api = L"https://api.github.com/repos/rockstche/rockstche/releases/latest?t=" +
                                 std::to_wstring(GetTickCount64());
        if (SUCCEEDED(URLDownloadToFileW(nullptr, api.c_str(), json.c_str(), 0, nullptr))) {
            std::ifstream input(json, std::ios::binary);
            const std::string text((std::istreambuf_iterator<char>(input)), std::istreambuf_iterator<char>());
            input.close();
            std::wstring tag = JsonValue(text, "tag_name");
            if (!tag.empty() && (tag[0] == L'v' || tag[0] == L'V')) tag.erase(0, 1);
            job->version = tag;
        }
        DeleteFileW(json.c_str());
    }
    const std::wstring url = L"https://github.com/rockstche/rockstche/releases/download/v" + job->version +
                             L"/rockstche-v" + job->version + L".zip";
    const bool fetch = job->step != RepairStep::Install;
    if (fetch && job->version.empty()) {
        *result = L"Não consegui saber a versão mais recente no GitHub. Confira a internet e tente de novo.";
    } else if (fetch && FAILED(URLDownloadToFileW(nullptr, url.c_str(), zip.c_str(), 0, &progress))) {
        *result = L"Não consegui baixar o pacote da versão " + job->version +
                  L". Confira a internet e tente de novo.";
    } else if (job->step == RepairStep::Download) {
        delete result;
        PostMessageW(job->window, PackageDownloaded, 0, 0);
        return 0;
    } else {
        std::wstring command = L"tar.exe -xf \"" + zip.wstring() + L"\" -C \"" + unpacked.wstring() + L"\"";
        STARTUPINFOW startup{sizeof(startup)};
        PROCESS_INFORMATION process{};
        if (CreateProcessW(nullptr, command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, temp, &startup, &process)) {
            WaitForSingleObject(process.hProcess, INFINITE);
            CloseHandle(process.hThread);
            CloseHandle(process.hProcess);
        }
        // The package's folder in the zip (ROCKSTCHE), or wherever its engine is.
        std::filesystem::path base = unpacked / L"ROCKSTCHE";
        if (!std::filesystem::is_regular_file(base / L"ROCKSTCHE-motor.exe", error)) {
            base = unpacked;
            for (const auto& entry : std::filesystem::directory_iterator(unpacked, error)) {
                if (std::filesystem::is_regular_file(entry.path() / L"ROCKSTCHE-motor.exe", error)) base = entry.path();
            }
        }
        // Everything of the full package that is missing here or of another
        // size: what was named missing, and all the rest a partial download
        // left out. The running launcher stays (its update comes by itself).
        const auto folder = LauncherFolder();
        int fixed = 0, wanted = 0;
        std::wstring failed;
        for (auto it = std::filesystem::recursive_directory_iterator(base, error);
             it != std::filesystem::recursive_directory_iterator(); it.increment(error)) {
            if (error || !it->is_regular_file(error)) continue;
            const auto relative = std::filesystem::relative(it->path(), base, error);
            if (error || relative.empty()) continue;
            if (_wcsicmp(relative.c_str(), L"ROCKSTCHE.exe") == 0) continue;
            const auto to = folder / relative;
            std::error_code sizeError;
            const auto have = std::filesystem::file_size(to, sizeError);
            const bool named = std::any_of(job->missing.begin(), job->missing.end(),
                                           [&](const std::wstring& name) { return _wcsicmp(name.c_str(), relative.c_str()) == 0; });
            if (!named && !sizeError && have == it->file_size(error)) continue;
            ++wanted;
            std::error_code copyError;
            std::filesystem::create_directories(to.parent_path(), copyError);
            if (std::filesystem::copy_file(it->path(), to, std::filesystem::copy_options::overwrite_existing, copyError)) {
                ++fixed;
            } else {
                failed += L"\n" + relative.wstring();
            }
        }
        *result = L"Pacote " + job->version + L" baixado: " + std::to_wstring(fixed) + L" de " + std::to_wstring(wanted) +
                  L" arquivo(s) que faltavam foram colocados na pasta do ROCKSTCHE.";
        if (!failed.empty()) {
            *result += L"\n\nNão consegui colocar:" + failed +
                       L"\n\nConfira se o antivírus não está apagando esses arquivos e tente de novo.";
        }
    }
    DeleteFileW(zip.c_str());
    std::filesystem::remove_all(unpacked, error);
    PostMessageW(job->window, VerifyDone, 0, reinterpret_cast<LPARAM>(result));
    return 0;
}

// ---------------------------------------------------------------------------
// Verificar e corrigir: what the launcher can see on this PC. The simple and
// safe things (the game's folder, the engine's files, the user's own Windows
// choices for games) it puts right itself, once asked; the rest (BIOS, driver,
// memory) it says how to do.
enum class Fix { None, Files, GameFolder, GpuPreference, GameMode, WindowedGames, UpdateMarker, NvShaderHeap };
struct Issue { std::wstring text; Fix fix; std::wstring data; };
constexpr wchar_t GpuPreferences[] = L"Software\\Microsoft\\DirectX\\UserGpuPreferences";
constexpr UINT DiagnosisFound = WM_APP + 6;

std::wstring RegText(HKEY root, const wchar_t* key, const wchar_t* name)
{
    wchar_t value[1024]{};
    DWORD size = sizeof(value);
    if (RegGetValueW(root, key, name, RRF_RT_REG_SZ, nullptr, value, &size) != ERROR_SUCCESS) return {};
    return value;
}

bool RegNumber(HKEY root, const wchar_t* key, const wchar_t* name, DWORD* value)
{
    DWORD size = sizeof(*value);
    return RegGetValueW(root, key, name, RRF_RT_REG_DWORD, nullptr, value, &size) == ERROR_SUCCESS;
}

bool SetRegText(const wchar_t* key, const wchar_t* name, const std::wstring& value)
{
    return RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ, value.c_str(),
                           static_cast<DWORD>((value.size() + 1) * sizeof(wchar_t))) == ERROR_SUCCESS;
}

// The most memory of the PC's own graphics cards, in MB (0: unknown):
// for the engine's "Memória da placa" by default (RTCHE_VRAM_MB).
unsigned long long CardMemoryMB()
{
    IDXGIFactory1* factory = nullptr;
    if (FAILED(CreateDXGIFactory1(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory)))) return 0;
    unsigned long long most = 0;
    IDXGIAdapter1* adapter = nullptr;
    for (UINT i = 0; factory->EnumAdapters1(i, &adapter) != DXGI_ERROR_NOT_FOUND; ++i) {
        DXGI_ADAPTER_DESC1 desc{};
        if (SUCCEEDED(adapter->GetDesc1(&desc)) && !(desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE))
            most = (std::max)(most, static_cast<unsigned long long>(desc.DedicatedVideoMemory) >> 20);
        adapter->Release();
    }
    factory->Release();
    return most;
}

// The PC's graphics cards, each once (Microsoft's basic display left out).
std::vector<std::wstring> GraphicsAdapters()
{
    std::vector<std::wstring> names;
    DISPLAY_DEVICEW device{sizeof(device)};
    for (DWORD i = 0; EnumDisplayDevicesW(nullptr, i, &device, 0); ++i) {
        const std::wstring name = device.DeviceString;
        if (!name.empty() && name.find(L"Microsoft") == std::wstring::npos &&
            std::find(names.begin(), names.end(), name) == names.end()) {
            names.push_back(name);
        }
        device = DISPLAY_DEVICEW{sizeof(device)};
    }
    return names;
}

// The game's folder looked for where it usually is: beside the launcher, at
// the root of a fixed drive, or one or two folders down.
std::filesystem::path FindGameFolder()
{
    namespace fs = std::filesystem;
    std::error_code error;
    for (const auto& close : {LauncherFolder(), LauncherFolder().parent_path()}) {
        if (fs::is_regular_file(close / GameExe, error)) return close;
    }
    const DWORD drives = GetLogicalDrives();
    for (wchar_t letter = L'C'; letter <= L'Z'; ++letter) {
        if (!(drives & (1u << (letter - L'A')))) continue;
        const fs::path root = std::wstring(1, letter) + L":\\";
        if (GetDriveTypeW(root.c_str()) != DRIVE_FIXED) continue;
        if (fs::is_regular_file(root / GameExe, error)) return root;
        try {
            for (const auto& top : fs::directory_iterator(root, fs::directory_options::skip_permission_denied, error)) {
                const auto name = top.path().filename().wstring();
                if (!top.is_directory(error) || name == L"Windows" || name[0] == L'$') continue;
                if (fs::is_regular_file(top.path() / GameExe, error)) return top.path();
                for (const auto& sub : fs::directory_iterator(top.path(), fs::directory_options::skip_permission_denied, error)) {
                    if (sub.is_directory(error) && fs::is_regular_file(sub.path() / GameExe, error)) return sub.path();
                }
            }
        } catch (const std::exception&) {
        }
    }
    return {};
}

// The newest game log's text ("" if there is none, or none written since `since`).
std::string NewestLog(std::filesystem::file_time_type since = (std::filesystem::file_time_type::min)())
{
    namespace fs = std::filesystem;
    std::error_code error;
    fs::path newest;
    fs::file_time_type when{};
    for (const auto& entry : fs::directory_iterator(ProfileFolder() / L"logs", error)) {
        const auto name = entry.path().filename().wstring();
        if (name.rfind(L"rockstche-", 0) != 0 && name != L"sem-launcher.log") continue;
        const auto time = entry.last_write_time(error);
        if (newest.empty() || time > when) { newest = entry.path(); when = time; }
    }
    if (newest.empty() || when < since || fs::file_size(newest, error) > (64ull << 20)) return {};
    std::ifstream input(newest, std::ios::binary);
    return std::string((std::istreambuf_iterator<char>(input)), std::istreambuf_iterator<char>());
}

// The NVIDIA driver's setting for the engine (more room for shaders: at the driver's own
// the game's many pipelines end sessions in 0x887A0005). The engine's "nvprofile" looks
// at it and sets it where it may; 2: only an administrator can. False only then.
bool NvShaderHeapSet()
{
    const auto folder = LauncherFolder();
    const auto motor = (folder / L"ROCKSTCHE-motor.exe").wstring();
    STARTUPINFOW startup{sizeof(startup)};
    PROCESS_INFORMATION process{};
    std::wstring command = L"\"" + motor + L"\" nvprofile";
    if (!CreateProcessW(motor.c_str(), command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, folder.c_str(), &startup, &process)) return true;
    DWORD code = 0;
    const bool ended = WaitForSingleObject(process.hProcess, 15000) == WAIT_OBJECT_0 && GetExitCodeProcess(process.hProcess, &code);
    if (!ended) TerminateProcess(process.hProcess, 1);
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);
    return !ended || code != 2;
}

bool SetNvShaderHeap()
{
    const auto folder = LauncherFolder();
    const auto motor = (folder / L"ROCKSTCHE-motor.exe").wstring();
    SHELLEXECUTEINFOW run{sizeof(run)};
    run.fMask = SEE_MASK_NOCLOSEPROCESS;
    run.lpVerb = L"runas";
    run.lpFile = motor.c_str();
    run.lpParameters = L"nvprofile";
    run.lpDirectory = folder.c_str();
    run.nShow = SW_HIDE;
    if (!ShellExecuteExW(&run) || !run.hProcess) return false;
    WaitForSingleObject(run.hProcess, 60000);
    DWORD code = 1;
    GetExitCodeProcess(run.hProcess, &code);
    CloseHandle(run.hProcess);
    return code == 0;
}

// What this card uses and the folder lacks, by name (Componentes).
std::wstring LackedByCard();

std::vector<Issue> Diagnose()
{
    std::vector<Issue> issues;
    namespace fs = std::filesystem;
    std::error_code error;
    // The game's folder.
    fs::path game;
    try { game = LoadGameFolder(); } catch (const std::exception&) {}
    if (game.empty() || !fs::is_regular_file(game / GameExe, error)) {
        const auto found = FindGameFolder();
        if (!found.empty()) {
            issues.push_back({L"A pasta do jogo não estava certa. Achei o jogo em: " + found.wstring(), Fix::GameFolder, found.wstring()});
        } else {
            issues.push_back({L"Não achei a pasta do jogo: escolha em Configurações → Jogo e cache → Escolher pasta.", Fix::None, {}});
        }
    }
    // The engine's files, and an update that did not finish.
    size_t total = 0;
    if (const auto missing = MissingFiles(&total); !missing.empty()) {
        issues.push_back({std::to_wstring(missing.size()) + L" arquivo(s) do ROCKSTCHE faltando ou danificados: baixo o pacote completo do GitHub e coloco tudo o que faltar.", Fix::Files, {}});
    }
    if (fs::exists(LauncherFolder() / L"atualizacao-falhou.txt", error)) {
        issues.push_back({L"A última atualização automática não terminou: confiro os arquivos de novo.", Fix::UpdateMarker, {}});
    }
    // Windows' own choices for games (this user's, no administrator needed).
    const auto adapters = GraphicsAdapters();
    const auto motor = (LauncherFolder() / L"ROCKSTCHE-motor.exe").wstring();
    if (adapters.size() > 1 && RegText(HKEY_CURRENT_USER, GpuPreferences, motor.c_str()).find(L"GpuPreference=2") == std::wstring::npos) {
        issues.push_back({L"Este PC tem mais de uma placa de vídeo: deixo o motor sempre na placa de alto desempenho.", Fix::GpuPreference, {}});
    }
    DWORD gameMode = 1;
    if (RegNumber(HKEY_CURRENT_USER, L"Software\\Microsoft\\GameBar", L"AutoGameModeEnabled", &gameMode) && gameMode == 0) {
        issues.push_back({L"O Modo de Jogo do Windows está desligado: ligo.", Fix::GameMode, {}});
    }
    if (RegText(HKEY_CURRENT_USER, GpuPreferences, L"DirectXUserGlobalSettings").find(L"SwapEffectUpgradeEnable=0") != std::wstring::npos) {
        issues.push_back({L"\"Otimizações para jogos em janela\" do Windows está desligado: ligo (menos atraso sem borda).", Fix::WindowedGames, {}});
    }
    // What only the player can do.
    const bool amd = std::any_of(adapters.begin(), adapters.end(), [](const std::wstring& name) {
        return name.find(L"AMD") != std::wstring::npos || name.find(L"Radeon") != std::wstring::npos;
    });
    if (!adapters.empty() && !amd) {
        issues.push_back({L"Placa sem ser AMD: a versão para NVIDIA está em ajustes e teste. Se o jogo cair, mande o log (botão Logs de erros).", Fix::None, {}});
    }
    const bool nvidia = std::any_of(adapters.begin(), adapters.end(), [](const std::wstring& name) {
        return name.find(L"NVIDIA") != std::wstring::npos;
    });
    if (nvidia && fs::is_regular_file(LauncherFolder() / L"ROCKSTCHE-motor.exe", error) && !NvShaderHeapSet()) {
        issues.push_back({L"Placa NVIDIA: falta um ajuste no driver que dá mais espaço para os shaders. Sem ele o jogo pode fechar com o erro 0x887A0005. "
                          L"Faço o ajuste (o Windows vai pedir permissão de administrador).", Fix::NvShaderHeap, {}});
    }
    if (const auto lacked = LackedByCard(); !lacked.empty()) {
        issues.push_back({L"Faltam componentes que a sua placa usa: " + lacked + L". Baixe na aba Componentes.", Fix::None, {}});
    }
    MEMORYSTATUSEX memory{sizeof(memory)};
    if (GlobalMemoryStatusEx(&memory)) {
        if (memory.ullTotalPhys < (15ull << 30)) {
            issues.push_back({L"Menos de 16 GB de RAM: o jogo usa cerca de 12 GB. Feche outros programas antes de jogar.", Fix::None, {}});
        }
        if (memory.ullTotalPageFile < memory.ullTotalPhys + (2ull << 30)) {
            issues.push_back({L"Arquivo de paginação do Windows desligado ou pequeno. Ligue em: Configurações do Windows → Sistema → Sobre → "
                              L"Configurações avançadas do sistema → Desempenho → Avançado → Memória virtual → \"Gerenciar automaticamente\".", Fix::None, {}});
        }
    }
    ULARGE_INTEGER freeBytes{};
    if (GetDiskFreeSpaceExW(ProfileFolder().root_path().c_str(), &freeBytes, nullptr, nullptr) && freeBytes.QuadPart < (10ull << 30)) {
        issues.push_back({L"Menos de 10 GB livres no disco " + ProfileFolder().root_name().wstring() +
                          L": os shaders e saves precisam de espaço.", Fix::None, {}});
    }
    // What the last game's log says.
    const std::string log = NewestLog();
    if (log.find("card memory the CPU maps supported=false") != std::string::npos) {
        issues.push_back({L"Resizable BAR / Smart Access Memory desligado (visto no último log). Ligue na BIOS da placa-mãe: "
                          L"\"Above 4G Decoding\" e \"Resizable BAR\" (ou SAM). Sem ele o jogo pode travar ou ficar com a tela preta.", Fix::None, {}});
    }
    if (log.find("device removed") != std::string::npos) {
        issues.push_back({std::wstring(L"Na última partida o driver da placa de vídeo caiu. Atualize o driver (") +
                              (nvidia ? L"NVIDIA App ou nvidia.com" : L"AMD Software: Adrenalin") +
                              L"); se acontecer de novo, mande o log (botão Logs de erros).", Fix::None, {}});
    }
    return issues;
}

DWORD WINAPI DiagnoseAtStart(LPVOID parameter)
{
    size_t count = 0;
    try {
        for (const auto& issue : Diagnose()) {
            if (issue.fix != Fix::None) ++count;
        }
    } catch (const std::exception&) {
    }
    PostMessageW(static_cast<HWND>(parameter), DiagnosisFound, count, 0);
    return 0;
}

void StartRepair(HWND window, int button, const std::vector<std::wstring>& missing, RepairStep step = RepairStep::Both);

void CheckAndFix(HWND window, int button)
{
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Feche o jogo antes de verificar.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        return;
    }
    SetStatus(window, L"Verificando arquivos, pasta do jogo e Windows...", {});
    UpdateWindow(window);
    const auto issues = Diagnose();
    std::wstring fixes, manual;
    for (const auto& issue : issues) (issue.fix == Fix::None ? manual : fixes) += L"\n• " + issue.text;
    constexpr wchar_t title[] = L"ROCKSTCHE - verificar e corrigir";
    if (issues.empty()) {
        size_t total = 0;
        MissingFiles(&total);
        const std::wstring done = L"Tudo certo: os " + std::to_wstring(total) +
                                  L" arquivos do motor, a pasta do jogo e os ajustes do Windows.";
        MessageBoxW(window, done.c_str(), title, MB_OK | MB_ICONINFORMATION);
        SetStatus(window, done, {});
        return;
    }
    std::wstring text;
    if (!fixes.empty()) text += L"O launcher corrige sozinho:" + fixes;
    if (!manual.empty()) text += (text.empty() ? L"" : L"\n\n") + std::wstring(L"Você precisa fazer:") + manual;
    if (fixes.empty()) {
        MessageBoxW(window, text.c_str(), title, MB_OK | MB_ICONWARNING);
        SetStatus(window, L"Nada para o launcher corrigir sozinho; veja o que você precisa fazer.", {});
        return;
    }
    text += L"\n\nCorrigir agora?";
    if (MessageBoxW(window, text.c_str(), title, MB_YESNO | MB_ICONQUESTION) != IDYES) {
        SetStatus(window, L"Nada foi mudado.", {});
        return;
    }
    int done = 0;
    bool files = false;
    const auto motor = (LauncherFolder() / L"ROCKSTCHE-motor.exe").wstring();
    for (const auto& issue : issues) {
        switch (issue.fix) {
        case Fix::GameFolder:
            try {
                SaveGameFolder(issue.data);
                SetDlgItemTextW(window, PathField, issue.data.c_str());
                ++done;
            } catch (const std::exception&) {
            }
            break;
        case Fix::GpuPreference:
            done += SetRegText(GpuPreferences, motor.c_str(), L"GpuPreference=2;");
            break;
        case Fix::GameMode: {
            const DWORD on = 1;
            done += RegSetKeyValueW(HKEY_CURRENT_USER, L"Software\\Microsoft\\GameBar", L"AutoGameModeEnabled", REG_DWORD, &on, sizeof(on)) == ERROR_SUCCESS;
            break;
        }
        case Fix::WindowedGames: {
            std::wstring global = RegText(HKEY_CURRENT_USER, GpuPreferences, L"DirectXUserGlobalSettings");
            const auto at = global.find(L"SwapEffectUpgradeEnable=0");
            if (at != std::wstring::npos) global[at + 24] = L'1';
            done += SetRegText(GpuPreferences, L"DirectXUserGlobalSettings", global);
            break;
        }
        case Fix::UpdateMarker: {
            std::error_code error;
            std::filesystem::remove(LauncherFolder() / L"atualizacao-falhou.txt", error);
            ++done;
            files = true;
            break;
        }
        case Fix::NvShaderHeap:
            done += SetNvShaderHeap();
            break;
        case Fix::Files:
            files = true;
            break;
        case Fix::None:
            break;
        }
    }
    InvalidateRect(window, nullptr, FALSE);
    const auto missing = files ? MissingFiles(nullptr) : std::vector<std::wstring>{};
    if (!missing.empty()) {
        // The full package is downloaded and everything missing put in place,
        // even for a download that left most of it out.
        partDownloading = L"Baixando o pacote do ROCKSTCHE";
        StartRepair(window, button, missing);
        return;
    }
    std::wstring report = std::to_wstring(done) + L" ajuste(s) feito(s).";
    if (!manual.empty()) report += L"\n\nAinda falta você fazer:" + manual;
    MessageBoxW(window, report.c_str(), title, MB_OK | MB_ICONINFORMATION);
    SetStatus(window, std::to_wstring(done) + L" ajuste(s) feito(s) pelo Verificar e corrigir.", {});
}

void StartRepair(HWND window, int button, const std::vector<std::wstring>& missing, RepairStep step)
{
    EnableWindow(GetDlgItem(window, button), FALSE);
    packageBusy = true;
    SetStatus(window, step == RepairStep::Install ? std::wstring(L"Instalando o que falta...")
                          : L"Baixando o pacote completo " + (appVersion.empty() ? std::wstring(L"mais recente") : appVersion) +
                          L" para colocar o que falta... (pode levar alguns minutos)", {});
    auto* job = new VerifyJob{window, appVersion, missing, step};
    if (HANDLE thread = CreateThread(nullptr, 0, RepairFiles, job, 0, nullptr)) {
        CloseHandle(thread);
    } else {
        delete job;
        packageBusy = false;
        EnableWindow(GetDlgItem(window, button), TRUE);
    }
}

// ---------------------------------------------------------------------------
// Componentes: what the game needs or can use on this PC, each with its state
// and, where something is missing, a button that gets it. The package's own
// parts come from this version's zip on GitHub ([`RepairFiles`]); the runtimes of
// Intel and NVIDIA and the add-ons for RTX cards from their own pages, each file
// looked at (SHA-256) before it is put in place ([`FetchRuntime`]); Visual C++
// and the DirectX runtime from Microsoft, opened only with Microsoft's
// signature; a driver from its maker's page.
enum Row { RowMotor, RowDirectX12, RowSdl, RowFidelity, RowXess, RowDlss, RowRr, RowStreamline, RowWarp, RowNr50, RowNr40, RowInt8, RowMfg,
           RowVisual, RowDirectX, RowDriver };
static_assert(RowDriver + 1 == PartCount, "a row without its button");
// The cards a component is for.
enum class Fits { Any, Rtx, Rtx50, Rtx20to40, Rtx20or30 };
struct RuntimeFile { const wchar_t* name; const wchar_t* member; unsigned long long size; const char* sha; };
// `pin`: the SHA-256 of the zip that `url` is; null: the files lie at `url` themselves.
// `size`: of the download. `official`: from the maker's own page. `bulk`: "Baixar tudo que
// falta" takes it too, where the card uses it.
struct Runtime {
    int row;
    const wchar_t* name;
    const wchar_t* about;
    const wchar_t* folder;
    const wchar_t* url;
    const char* pin;
    const wchar_t* maker;
    unsigned long long size;
    Fits fits;
    bool official;
    bool bulk;
    const RuntimeFile* files;
    int count;
};
#include "componentes.h"

const Runtime* RuntimeOf(int row)
{
    for (const auto& one : Runtimes) {
        if (one.row == row) return &one;
    }
    return nullptr;
}

// The rows that come with the package.
bool OfPackage(int row) { return row <= RowFidelity || row == RowWarp; }

enum class PartState { Ok, Missing, Optional, Old };
struct Part { std::wstring name, about, shown, button; PartState state = PartState::Ok; };
std::vector<Part> parts;
// Downloaded and waiting for "Instalar": the package and Microsoft's installers.
bool packageReady = false;
std::map<int, std::filesystem::path> installers;
std::wstring driverPage;
constexpr UINT InstallerReady = WM_APP + 21;
struct InstallerJob { HWND window; std::wstring url; std::filesystem::path file; std::wstring name; int part; bool run; };
constexpr wchar_t VcRedistUrl[] = L"https://aka.ms/vs/17/release/vc_redist.x64.exe";
constexpr wchar_t DirectXUrl[] = L"https://download.microsoft.com/download/1/7/1/1718CCC4-6315-4D8E-9543-8E28A4E18C4C/dxwebsetup.exe";

// The runtime being fetched (its row; -1: none), its percent, and the rows waiting.
int fetching = -1;
int fetchedPercent = 0;
std::vector<int> fetchQueue;
std::atomic<bool> fetchStop{false};
constexpr UINT RuntimeProgress = WM_APP + 25;
constexpr UINT RuntimeDone = WM_APP + 26;
struct RuntimeJob { HWND window; const Runtime* runtime; std::filesystem::path folder; };

// The name of the card with the most memory of its own: the one the game runs on,
// where the processor has graphics too.
std::wstring FindMainCard()
{
    IDXGIFactory1* factory = nullptr;
    if (FAILED(CreateDXGIFactory1(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory)))) return {};
    std::wstring name;
    SIZE_T most = 0;
    IDXGIAdapter1* adapter = nullptr;
    for (UINT i = 0; factory->EnumAdapters1(i, &adapter) != DXGI_ERROR_NOT_FOUND; ++i) {
        DXGI_ADAPTER_DESC1 desc{};
        if (SUCCEEDED(adapter->GetDesc1(&desc)) && !(desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE) && desc.DedicatedVideoMemory > most) {
            most = desc.DedicatedVideoMemory;
            name = desc.Description;
        }
        adapter->Release();
    }
    factory->Release();
    return name;
}

const std::wstring& MainCard()
{
    static const std::wstring card = FindMainCard();
    return card;
}

// The series of an RTX card (3: an RTX 3060); 0: another card.
int RtxSeries()
{
    const auto card = recomendado::Upper(MainCard());
    return recomendado::Has(card, L"NVIDIA") ? recomendado::NumberAfter(card, L"RTX") / 1000 : 0;
}

bool RtxCard() { return recomendado::Has(recomendado::Upper(MainCard()), L"NVIDIA") && recomendado::Has(recomendado::Upper(MainCard()), L"RTX"); }

// Whether this PC's card uses what is for `fits`, and which cards do.
bool Suits(Fits fits)
{
    const int series = RtxSeries();
    switch (fits) {
    case Fits::Rtx: return RtxCard();
    case Fits::Rtx50: return series == 5;
    case Fits::Rtx20to40: return series >= 2 && series <= 4;
    case Fits::Rtx20or30: return series == 2 || series == 3;
    default: return true;
    }
}

std::wstring OnlyFor(Fits fits)
{
    switch (fits) {
    case Fits::Rtx: return L"Só para placas RTX";
    case Fits::Rtx50: return L"Só para RTX 50";
    case Fits::Rtx20to40: return L"Só para RTX 20, 30 e 40";
    case Fits::Rtx20or30: return L"Só para RTX 20 e 30";
    default: return {};
    }
}

// How many of a runtime's files are in place; `other`: one of them of another size (a
// version put there by hand).
int FilesInPlace(const Runtime& one, bool* other = nullptr)
{
    int there = 0;
    const auto folder = LauncherFolder() / one.folder;
    for (int k = 0; k < one.count; ++k) {
        std::error_code error;
        const auto size = std::filesystem::file_size(folder / one.files[k].name, error);
        if (error) continue;
        ++there;
        if (other && size != one.files[k].size) *other = true;
    }
    return there;
}

// Whether a file of the package belongs to a runtime's row.
bool OfRuntime(const std::wstring& path)
{
    for (const auto& one : Runtimes) {
        for (int k = 0; k < one.count; ++k) {
            if (_wcsicmp(path.c_str(), (std::wstring(one.folder) + L"\\" + one.files[k].name).c_str()) == 0) return true;
        }
    }
    return false;
}

std::wstring LackedByCard()
{
    std::wstring names;
    for (const auto& one : Runtimes) {
        if (!one.bulk || one.fits == Fits::Any || !Suits(one.fits) || FilesInPlace(one) == one.count) continue;
        names += (names.empty() ? L"" : L", ") + std::wstring(one.name);
    }
    return names;
}

std::wstring Megabytes(unsigned long long bytes) { return std::to_wstring((bytes + (1ull << 19)) >> 20) + L" MB"; }

// The driver of the PC's card: its version and day, from Windows' own record.
bool CardDriver(std::wstring* card, std::wstring* version, SYSTEMTIME* day)
{
    DISPLAY_DEVICEW device{sizeof(device)};
    const std::wstring main = MainCard();
    bool found = false;
    for (DWORD i = 0; EnumDisplayDevicesW(nullptr, i, &device, 0); ++i) {
        const std::wstring name = device.DeviceString;
        std::wstring key = device.DeviceKey;
        const std::wstring machine = L"\\Registry\\Machine\\";
        const bool own = name.find(L"AMD") != std::wstring::npos || name.find(L"Radeon") != std::wstring::npos ||
                         name.find(L"NVIDIA") != std::wstring::npos || name.find(L"Intel") != std::wstring::npos;
        if (own && key.size() > machine.size() && _wcsnicmp(key.c_str(), machine.c_str(), machine.size()) == 0) {
            key.erase(0, machine.size());
            const std::wstring date = RegText(HKEY_LOCAL_MACHINE, key.c_str(), L"DriverDate");
            SYSTEMTIME at{};
            int month = 0, dayOf = 0, year = 0;
            if (swscanf_s(date.c_str(), L"%d-%d-%d", &month, &dayOf, &year) == 3) {
                at.wMonth = static_cast<WORD>(month);
                at.wDay = static_cast<WORD>(dayOf);
                at.wYear = static_cast<WORD>(year);
                if (!found || name == main) {
                    *card = name;
                    *version = RegText(HKEY_LOCAL_MACHINE, key.c_str(), L"DriverVersion");
                    *day = at;
                    found = true;
                }
            }
        }
        device = DISPLAY_DEVICEW{sizeof(device)};
    }
    return found;
}

void ScanParts()
{
    namespace fs = std::filesystem;
    std::error_code error;
    parts.assign(PartCount, {});
    const auto folder = LauncherFolder();
    const auto missing = MissingFiles(nullptr);
    const auto lacks = [&](std::initializer_list<const wchar_t*> folders) {
        size_t count = 0;
        for (const auto& file : missing) {
            for (const wchar_t* name : folders) count += _wcsnicmp(file.c_str(), name, wcslen(name)) == 0;
        }
        return count;
    };
    const auto own = [&](int at, const wchar_t* name, const wchar_t* about, size_t gone, bool there) {
        auto& part = parts[at];
        part.name = name;
        part.about = about;
        part.state = gone || !there ? PartState::Missing : PartState::Ok;
        part.shown = gone ? (gone == 1 ? std::wstring(L"1 arquivo falta ou é de outra versão") : std::to_wstring(gone) + L" arquivos faltam ou são de outra versão") : there ? L"Instalado" : L"Faltando";
        part.button = part.state == PartState::Missing ? L"Baixar" : L"";
    };
    const auto has = [&](const wchar_t* file) { return fs::is_regular_file(folder / file, error); };
    const size_t directx = lacks({L"D3D12\\"}), controls = lacks({L"sdl\\"}), fidelity = lacks({L"fidelityfx-fsr4\\"}), warp = lacks({L"dlss\\nvngx_latewarp.dll"});
    const size_t fetched = static_cast<size_t>(std::count_if(missing.begin(), missing.end(), OfRuntime));
    own(RowMotor, L"Motor ROCKSTCHE", L"O motor, os shaders prontos e as bibliotecas que vêm no pacote",
        missing.size() - directx - controls - fidelity - warp - fetched, has(L"ROCKSTCHE-motor.exe"));
    if (parts[RowMotor].state == PartState::Ok && fs::exists(folder / L"atualizacao-falhou.txt", error)) {
        parts[RowMotor].state = PartState::Missing;
        parts[RowMotor].shown = L"Atualização pela metade";
        parts[RowMotor].button = L"Baixar";
    }
    own(RowDirectX12, L"DirectX 12 (Agility SDK)", L"A versão do DirectX 12 que o motor usa. Sem ela o jogo não abre", directx, has(L"D3D12\\D3D12Core.dll"));
    own(RowSdl, L"SDL 3", L"Controles: PlayStation (DualSense e DualShock 4), vibração, gatilhos e touchpad", controls, has(L"sdl\\SDL3.dll"));
    own(RowFidelity, L"AMD FidelityFX", L"FSR (upscaler) e o gerador de quadros FSR, para qualquer placa", fidelity, has(L"fidelityfx-fsr4\\amd_fidelityfx_loader_dx12.dll"));
    own(RowWarp, L"NVIDIA Reflex Frame Warp", L"A câmera responde mais rápido. Para placas RTX com o Reflex ligado", warp, has(L"dlss\\nvngx_latewarp.dll"));
    if (!RtxCard()) {
        auto& part = parts[RowWarp];
        part.shown = part.state == PartState::Ok ? L"Instalado (só placas RTX usam)" : L"Só para placas RTX";
        part.state = PartState::Optional;
    }
    for (const auto& one : Runtimes) {
        auto& part = parts[one.row];
        part.name = one.name;
        part.about = one.about;
        bool other = false;
        const int there = FilesInPlace(one, &other);
        const bool suits = Suits(one.fits);
        if (there == one.count) {
            part.state = suits ? PartState::Ok : PartState::Optional;
            part.shown = !suits ? L"Instalado (esta placa não usa)" : other ? L"Instalado (outra versão)" : L"Instalado";
            part.button = other ? L"Baixar" : L"";
        } else {
            part.state = suits && one.bulk ? PartState::Missing : PartState::Optional;
            part.shown = !suits ? OnlyFor(one.fits) : there ? L"Faltam arquivos" : one.bulk ? L"Faltando" : L"Opcional, não instalado";
            part.button = L"Baixar";
        }
        const bool waiting = std::find(fetchQueue.begin(), fetchQueue.end(), one.row) != fetchQueue.end();
        if (fetching == one.row || waiting) {
            part.state = PartState::Old;
            part.shown = waiting ? std::wstring(L"Na fila") : L"Baixando " + std::to_wstring(fetchedPercent) + L"%";
            part.button = L"Cancelar";
        }
    }

    wchar_t system[MAX_PATH]{};
    GetSystemDirectoryW(system, MAX_PATH);
    auto& visual = parts[RowVisual];
    visual.name = L"Visual C++ 2015-2022 (x64)";
    visual.about = L"Opcional: o motor já traz o dele. Outros programas e mods usam";
    const std::wstring installed = RegText(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft\\VisualStudio\\14.0\\VC\\Runtimes\\x64", L"Version");
    const bool visualThere = fs::is_regular_file(fs::path(system) / L"vcruntime140_1.dll", error) &&
                             fs::is_regular_file(fs::path(system) / L"msvcp140.dll", error);
    visual.state = visualThere ? PartState::Ok : PartState::Optional;
    visual.shown = visualThere ? (installed.empty() ? L"Instalado" : L"Instalado (" + installed + L")") : L"Não instalado";
    visual.button = visualThere ? L"" : L"Baixar";
    auto& runtime = parts[RowDirectX];
    runtime.name = L"DirectX Runtime (junho de 2010)";
    runtime.about = L"Opcional: o motor não usa. Jogos antigos e alguns mods usam";
    int older = 0;
    for (const wchar_t* name : {L"d3dx9_43.dll", L"d3dx11_43.dll", L"D3DCompiler_43.dll", L"XAudio2_7.dll", L"xinput1_3.dll"}) {
        older += fs::is_regular_file(fs::path(system) / name, error);
    }
    runtime.state = older == 5 ? PartState::Ok : PartState::Optional;
    runtime.shown = older == 5 ? L"Instalado" : older ? L"Incompleto" : L"Não instalado";
    runtime.button = older == 5 ? L"" : L"Baixar";

    auto& driver = parts[RowDriver];
    driver.name = L"Driver da placa de vídeo";
    driver.button = L"Abrir site";
    std::wstring card, version;
    SYSTEMTIME day{}, now{};
    if (CardDriver(&card, &version, &day)) {
        GetLocalTime(&now);
        const int months = (now.wYear - day.wYear) * 12 + now.wMonth - day.wMonth;
        wchar_t date[32]{};
        swprintf_s(date, L"%02u/%02u/%04u", day.wDay, day.wMonth, day.wYear);
        driver.about = card + L", versão " + version;
        driver.state = months > 6 ? PartState::Old : PartState::Ok;
        driver.shown = std::wstring(months > 6 ? L"Antigo: " : L"De ") + date;
        driverPage = card.find(L"NVIDIA") != std::wstring::npos ? L"https://www.nvidia.com/pt-br/drivers/"
                   : card.find(L"Intel") != std::wstring::npos ? L"https://www.intel.com.br/content/www/br/pt/download-center/home.html"
                   : L"https://www.amd.com/pt/support/download/drivers.html";
    } else {
        driver.about = L"O Windows não disse qual driver está instalado";
        driver.state = PartState::Old;
        driver.shown = L"Não identificado";
        driverPage = L"https://www.amd.com/pt/support/download/drivers.html";
    }
}

// What an engine that closed with `code` ran into, and what to do about it.
const wchar_t* WhyEnded(DWORD code)
{
    switch (code) {
    case 0xC0000135: return L"Falta um arquivo (DLL) na pasta do ROCKSTCHE. Abra a aba Componentes e clique em Baixar.";
    case 0xC000007B:
    case 0xC0000139:
    case 0xC0000138: return L"Um arquivo (DLL) da pasta é de outra versão ou está estragado. Baixe o pacote completo numa pasta nova.";
    case 0xC0000022: return L"O Windows ou o antivírus bloqueou o motor. Libere a pasta do ROCKSTCHE no antivírus.";
    case 0xC000012D:
    case 0xC0000017: return L"Faltou memória. Feche outros programas e deixe o arquivo de paginação do Windows no automático.";
    case 0x887A0005:
    case 0x887A0006:
    case 0x887A0007:
    case 0x887A0020: return L"O driver da placa de vídeo caiu. Atualize o driver e tire overclock ou undervolt, se houver.";
    case 0xC0000005: return L"O motor acessou uma memória que não podia. Se repetir, mande esta mensagem e o log.";
    case 0xC0000409:
    case 0x80000003: return L"O motor parou sozinho por um erro que ele mesmo achou. A linha do log abaixo diz qual.";
    default: return L"";
    }
}

// The last error line of the log written since `since` ("" if none).
std::wstring LastLogError(std::filesystem::file_time_type since)
{
    const std::string log = NewestLog(since);
    std::string found;
    for (size_t at = 0; at < log.size();) {
        size_t end = log.find('\n', at);
        if (end == std::string::npos) end = log.size();
        const std::string line = log.substr(at, end - at);
        if (line.find("ERROR") != std::string::npos || line.find("panicked") != std::string::npos) found = line;
        at = end + 1;
    }
    while (!found.empty() && (found.back() == '\r' || found.back() == ' ')) found.pop_back();
    if (found.size() > 400) found = found.substr(0, 400) + "...";
    const int size = MultiByteToWideChar(CP_UTF8, 0, found.data(), static_cast<int>(found.size()), nullptr, 0);
    std::wstring text(size, L'\0');
    MultiByteToWideChar(CP_UTF8, 0, found.data(), static_cast<int>(found.size()), text.data(), size);
    return text;
}

// The message of an engine that closed with an error: what a player can copy
// (Ctrl+C) and send, with all it takes to look into it.
std::wstring EndedMessage(DWORD code, std::filesystem::file_time_type since)
{
    wchar_t number[16]{};
    swprintf_s(number, L"0x%08lX", code);
    std::wstring text = std::wstring(L"O motor do ROCKSTCHE foi encerrado. Código: ") + number;
    if (const std::wstring why = WhyEnded(code); !why.empty()) text += L"\n\n" + why;
    if (const std::wstring line = LastLogError(since); !line.empty()) text += L"\n\nÚltimo erro no log:\n" + line;
    std::wstring card, version;
    SYSTEMTIME day{};
    text += L"\n\nVersão " + (appVersion.empty() ? std::wstring(L"?") : appVersion);
    if (CardDriver(&card, &version, &day)) text += L" · " + card + L" · driver " + version;
    text += L"\n\nPara pedir ajuda: aperte Ctrl+C aqui para copiar esta mensagem e mande junto com o log "
            L"(botão Logs de erros).";
    return text;
}

// The buttons of the rows that are seen, each in its place.
void PlaceParts(HWND window)
{
    for (int i = 0; i < PartCount; ++i) {
        const int row = i - partsAt;
        const bool seen = currentPage == 3 && row >= 0 && row < PartsShown && i < static_cast<int>(parts.size()) && !parts[i].button.empty();
        SetWindowPos(GetDlgItem(window, PartFirst + i), nullptr, ClientW - 40 - 150, RowsTop + (std::clamp)(row, 0, PartsShown - 1) * PartH + 8, 0, 0,
                     SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOCOPYBITS | (seen ? SWP_SHOWWINDOW : SWP_HIDEWINDOW));
    }
}

// Scans, and puts the rows' buttons as each one needs.
void ShowParts(HWND window)
{
    ScanParts();
    bool wanted = false;
    for (int i = 0; i < PartCount; ++i) {
        HWND button = GetDlgItem(window, PartFirst + i);
        // Got already: the same button installs it.
        const bool ready = OfPackage(i) ? packageReady : installers.count(i) != 0;
        if (i != RowDriver && !RuntimeOf(i) && !parts[i].button.empty() && ready) {
            parts[i].button = L"Instalar";
            parts[i].shown = L"Baixado, falta instalar";
            if (parts[i].state == PartState::Missing) parts[i].state = PartState::Old;
        }
        SetWindowTextW(button, parts[i].button.c_str());
        InvalidateRect(button, nullptr, FALSE);
        if (OfPackage(i) ? !parts[i].button.empty() : RuntimeOf(i) && parts[i].state == PartState::Missing) wanted = true;
    }
    PlaceParts(window);
    SetDlgItemTextW(window, FetchAllButton, packageReady ? L"Instalar tudo" : L"Baixar tudo que falta");
    EnableWindow(GetDlgItem(window, FetchAllButton), wanted && !packageBusy);
    InvalidateRect(window, nullptr, FALSE);
}

// ---------------------------------------------------------------------------
// The runtimes' downloads: https only, on a thread of their own, one at a time. What
// comes is looked at (the zip's SHA-256, then each file's) before anything is put in the
// ROCKSTCHE folder; what is not what it should be is thrown away.
class Sha256 {
public:
    Sha256() { if (BCryptCreateHash(BCRYPT_SHA256_ALG_HANDLE, &hash_, nullptr, 0, nullptr, 0, 0) != 0) hash_ = nullptr; }
    ~Sha256() { if (hash_) BCryptDestroyHash(hash_); }
    Sha256(const Sha256&) = delete;
    Sha256& operator=(const Sha256&) = delete;
    void Add(char* data, size_t size) { if (hash_ && BCryptHashData(hash_, reinterpret_cast<PUCHAR>(data), static_cast<ULONG>(size), 0) != 0) failed_ = true; }
    // As in componentes.h: 64 small letters and digits; "" if Windows could not.
    std::string Text()
    {
        unsigned char sum[32]{};
        if (!hash_ || failed_ || BCryptFinishHash(hash_, sum, sizeof(sum), 0) != 0) return {};
        std::string text;
        for (const unsigned char byte : sum) {
            text += "0123456789abcdef"[byte >> 4];
            text += "0123456789abcdef"[byte & 15];
        }
        return text;
    }
private:
    BCRYPT_HASH_HANDLE hash_ = nullptr;
    bool failed_ = false;
};

std::string Sha256Of(const std::filesystem::path& file)
{
    std::ifstream input(file, std::ios::binary);
    if (!input) return {};
    Sha256 sum;
    std::vector<char> buffer(1u << 20);
    while (input.read(buffer.data(), static_cast<std::streamsize>(buffer.size())) || input.gcount() > 0) sum.Add(buffer.data(), static_cast<size_t>(input.gcount()));
    return input.bad() ? std::string() : sum.Text();
}

// `url` into `file`. `tell` hears how much has come; false from it stops. Whether all of it
// came; if not, `why`.
bool Download(const std::wstring& url, const std::filesystem::path& file, const std::function<bool(unsigned long long)>& tell, std::wstring& why)
{
    struct Handle {
        HINTERNET h;
        ~Handle() { if (h) WinHttpCloseHandle(h); }
    };
    why = L"Confira a internet e tente de novo.";
    wchar_t host[256]{}, path[2048]{};
    URL_COMPONENTSW address{sizeof(address)};
    address.lpszHostName = host;
    address.dwHostNameLength = ARRAYSIZE(host);
    address.lpszUrlPath = path;
    address.dwUrlPathLength = ARRAYSIZE(path);
    if (!WinHttpCrackUrl(url.c_str(), 0, 0, &address) || address.nScheme != INTERNET_SCHEME_HTTPS) return false;
    const Handle session{HttpSession(30000)};
    const Handle connection{session.h ? WinHttpConnect(session.h, host, address.nPort, 0) : nullptr};
    // (GitHub answers with the address of the file's own server, followed as long as it is https.)
    const Handle request{connection.h ? WinHttpOpenRequest(connection.h, L"GET", path, nullptr, WINHTTP_NO_REFERER,
                                                           WINHTTP_DEFAULT_ACCEPT_TYPES, WINHTTP_FLAG_SECURE) : nullptr};
    if (!request.h || !WinHttpSendRequest(request.h, WINHTTP_NO_ADDITIONAL_HEADERS, 0, WINHTTP_NO_REQUEST_DATA, 0, 0, 0) ||
        !WinHttpReceiveResponse(request.h, nullptr)) return false;
    DWORD status = 0, size = sizeof(status);
    WinHttpQueryHeaders(request.h, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX, &status, &size, WINHTTP_NO_HEADER_INDEX);
    if (status != 200) {
        why = L"O site respondeu com o erro " + std::to_wstring(status) + L". Tente de novo mais tarde.";
        return false;
    }
    DWORD expected = 0;
    size = sizeof(expected);
    const bool known = WinHttpQueryHeaders(request.h, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX,
                                           &expected, &size, WINHTTP_NO_HEADER_INDEX) != FALSE;
    std::ofstream output(file, std::ios::binary | std::ios::trunc);
    std::vector<char> buffer(256u << 10);
    unsigned long long got = 0;
    for (;;) {
        DWORD read = 0;
        if (!WinHttpReadData(request.h, buffer.data(), static_cast<DWORD>(buffer.size()), &read)) return false;
        if (!read) break;
        if (!output.write(buffer.data(), read)) {
            why = L"Não consegui gravar no disco: veja se há espaço livre.";
            return false;
        }
        got += read;
        if (!tell(got)) return false;
    }
    output.close();
    if (!output) {
        why = L"Não consegui gravar no disco: veja se há espaço livre.";
        return false;
    }
    return !known || got == expected;
}

// Gets a runtime and puts it in place; what went wrong, or "".
std::wstring GetRuntime(const RuntimeJob& job, const std::filesystem::path& work)
{
    namespace fs = std::filesystem;
    const auto& one = *job.runtime;
    std::error_code error;
    fs::remove_all(work, error);
    fs::create_directories(work);
    unsigned long long needed = one.size + (200ull << 20);
    for (int k = 0; k < one.count; ++k) needed += one.files[k].size;
    ULARGE_INTEGER room{};
    if (GetDiskFreeSpaceExW(work.c_str(), &room, nullptr, nullptr) && room.QuadPart < needed) {
        return L"Falta espaço no disco " + work.root_name().wstring() + L" para baixar: libere " + Megabytes(needed - room.QuadPart) + L" e tente de novo.";
    }
    unsigned long long before = 0;
    int last = -1;
    const auto tell = [&](unsigned long long got) {
        const int percent = static_cast<int>((std::min)(100ull, (before + got) * 100 / one.size));
        if (percent != last) {
            last = percent;
            PostMessageW(job.window, RuntimeProgress, static_cast<WPARAM>(one.row), percent);
        }
        return !fetchStop.load();
    };
    const auto from = [&](int k) { return work / (one.pin ? one.files[k].member : one.files[k].name); };
    std::wstring why;
    if (one.pin) {
        const auto zip = work / L"pacote.zip";
        if (!Download(one.url, zip, tell, why)) return L"Não consegui baixar. " + why;
        if (Sha256Of(zip) != one.pin) return L"O arquivo baixado não é o esperado, então não usei. Tente de novo.";
        wchar_t system[MAX_PATH]{};
        GetSystemDirectoryW(system, MAX_PATH);
        std::wstring command = L"\"" + std::wstring(system) + L"\\tar.exe\" -xf \"" + zip.wstring() + L"\" -C \"" + work.wstring() + L"\"";
        for (int k = 0; k < one.count; ++k) command += L" \"" + std::wstring(one.files[k].member) + L"\"";
        STARTUPINFOW startup{sizeof(startup)};
        PROCESS_INFORMATION process{};
        if (!CreateProcessW(nullptr, command.data(), nullptr, nullptr, FALSE, CREATE_NO_WINDOW, nullptr, work.c_str(), &startup, &process)) {
            return L"Não consegui abrir o pacote baixado: falta o tar.exe do Windows.";
        }
        WaitForSingleObject(process.hProcess, INFINITE);
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    } else {
        for (int k = 0; k < one.count; ++k) {
            if (!Download(std::wstring(one.url) + L"/" + one.files[k].name, from(k), tell, why)) return L"Não consegui baixar. " + why;
            before += one.files[k].size;
        }
    }
    // Every file is looked at before the first is put in place.
    for (int k = 0; k < one.count; ++k) {
        if (fs::file_size(from(k), error) != one.files[k].size || error || Sha256Of(from(k)) != one.files[k].sha) {
            return std::wstring(L"O arquivo ") + one.files[k].name + L" não é o esperado, então não usei nada. Tente de novo.";
        }
    }
    for (int k = 0; k < one.count; ++k) {
        const auto to = job.folder / one.folder / one.files[k].name;
        const auto beside = fs::path(to.wstring() + L".novo");
        fs::create_directories(to.parent_path(), error);
        if (!CopyFileW(from(k).c_str(), beside.c_str(), FALSE) ||
            !MoveFileExW(beside.c_str(), to.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)) {
            DeleteFileW(beside.c_str());
            return std::wstring(L"Não consegui colocar ") + one.files[k].name + L" na pasta do ROCKSTCHE. Feche o jogo, veja se o antivírus não bloqueou e tente de novo.";
        }
    }
    return {};
}

DWORD WINAPI FetchRuntime(LPVOID parameter)
{
    const std::unique_ptr<RuntimeJob> job(static_cast<RuntimeJob*>(parameter));
    auto* result = new std::wstring;
    try {
        wchar_t temp[MAX_PATH]{};
        GetTempPathW(MAX_PATH, temp);
        const auto work = std::filesystem::path(temp) / (L"rockstche-componente-" + std::to_wstring(job->runtime->row));
        *result = GetRuntime(*job, work);
        std::error_code error;
        std::filesystem::remove_all(work, error);
    } catch (const std::exception&) {
        *result = L"Não consegui gravar os arquivos. Veja se há espaço livre no disco.";
    }
    PostMessageW(job->window, RuntimeDone, static_cast<WPARAM>(job->runtime->row), reinterpret_cast<LPARAM>(result));
    return 0;
}

// The next of the rows waiting, once nothing else is being fetched.
void NextFetch(HWND window)
{
    if (fetching >= 0 || packageBusy || fetchQueue.empty()) return;
    const int row = fetchQueue.front();
    fetchQueue.erase(fetchQueue.begin());
    fetching = row;
    fetchedPercent = 0;
    fetchStop = false;
    auto* job = new RuntimeJob{window, RuntimeOf(row), LauncherFolder()};
    if (HANDLE thread = CreateThread(nullptr, 0, FetchRuntime, job, 0, nullptr)) {
        CloseHandle(thread);
        SetStatus(window, std::wstring(L"Baixando ") + RuntimeOf(row)->name + L"... (o launcher continua respondendo)", {});
    } else {
        delete job;
        fetching = -1;
    }
}

// The button of a runtime's row: gets it, or gives up while it comes.
void AskRuntime(HWND window, const Runtime& one)
{
    if (const auto at = std::find(fetchQueue.begin(), fetchQueue.end(), one.row); at != fetchQueue.end()) {
        fetchQueue.erase(at);
        ShowParts(window);
        return;
    }
    if (fetching == one.row) {
        fetchStop = true;
        SetStatus(window, std::wstring(L"Cancelando o download: ") + one.name + L"...", {});
        return;
    }
    std::wstring ask = std::wstring(L"Baixar e instalar: ") + one.name + L"?\n\nDe onde vem: " + one.maker + L"\nTamanho: " + Megabytes(one.size) +
                       L"\n\nO arquivo é conferido antes de entrar na pasta do ROCKSTCHE. Saves e configurações ficam como estão.";
    if (one.row == RowNr50) ask += L"\n\nAtenção: a página não é da NVIDIA. O arquivo tem a assinatura dela e é conferido.";
    else if (!one.official) ask += L"\n\nAtenção: não é um arquivo oficial da NVIDIA. É feito ou modificado por outro projeto. Instale só se quiser testar.";
    if (!Suits(one.fits)) ask += L"\n\n" + OnlyFor(one.fits) + L": na placa deste PC ele não muda nada.";
    if (one.row == RowMfg || one.row == RowInt8 || !one.bulk) ask += L"\n\nDepois de instalar, ligue em Configurações → NVIDIA RTX.";
    if (MessageBoxW(window, ask.c_str(), L"ROCKSTCHE - componentes", MB_YESNO | (one.official ? MB_ICONQUESTION : MB_ICONWARNING)) != IDYES) return;
    fetchQueue.push_back(one.row);
    NextFetch(window);
    ShowParts(window);
}

// "Baixar tudo que falta": the package's parts and the runtimes this card uses.
void FetchEverything(HWND window)
{
    bool package = false;
    std::vector<int> rows;
    std::wstring list;
    for (int i = 0; i < PartCount; ++i) {
        if (OfPackage(i) && !parts[i].button.empty()) package = true;
        if (const auto* one = RuntimeOf(i); one && parts[i].state == PartState::Missing) {
            rows.push_back(i);
            list += L"\n• " + parts[i].name + L" (" + Megabytes(one->size) + L", " + one->maker + L")";
        }
    }
    if (package) list = L"\n• Pacote do ROCKSTCHE (cerca de 250 MB, página do ROCKSTCHE no GitHub)" + list;
    if (list.empty()) return;
    if (MessageBoxW(window, (L"Baixar e instalar o que falta neste PC?\n" + list +
                             L"\n\nTudo é conferido antes de entrar na pasta. Saves, perfis e configurações ficam como estão.").c_str(),
                    L"ROCKSTCHE - componentes", MB_YESNO | MB_ICONQUESTION) != IDYES) return;
    fetchQueue.insert(fetchQueue.end(), rows.begin(), rows.end());
    if (package) {
        std::error_code error;
        std::filesystem::remove(LauncherFolder() / L"atualizacao-falhou.txt", error);
        partDownloading = L"Baixando o pacote do ROCKSTCHE";
        StartRepair(window, VerifyButton, MissingFiles(nullptr));
    } else {
        NextFetch(window);
    }
    ShowParts(window);
}

// Whether Windows trusts the file's signature and Microsoft made it.
bool SignedByMicrosoft(const std::filesystem::path& file)
{
    WINTRUST_FILE_INFO info{sizeof(info)};
    info.pcwszFilePath = file.c_str();
    WINTRUST_DATA data{sizeof(data)};
    data.dwUIChoice = WTD_UI_NONE;
    data.fdwRevocationChecks = WTD_REVOKE_NONE;
    data.dwUnionChoice = WTD_CHOICE_FILE;
    data.pFile = &info;
    data.dwStateAction = WTD_STATEACTION_VERIFY;
    GUID action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    bool good = WinVerifyTrust(static_cast<HWND>(INVALID_HANDLE_VALUE), &action, &data) == ERROR_SUCCESS;
    if (good) {
        good = false;
        if (auto* provider = WTHelperProvDataFromStateData(data.hWVTStateData)) {
            if (auto* signer = WTHelperGetProvSignerFromChain(provider, 0, FALSE, 0)) {
                if (auto* certificate = WTHelperGetProvCertFromChain(signer, 0)) {
                    wchar_t name[256]{};
                    CertGetNameStringW(certificate->pCert, CERT_NAME_ATTR_TYPE, 0, const_cast<char*>(szOID_ORGANIZATION_NAME), name, ARRAYSIZE(name));
                    good = wcscmp(name, L"Microsoft Corporation") == 0;
                }
            }
        }
    }
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    WinVerifyTrust(static_cast<HWND>(INVALID_HANDLE_VALUE), &action, &data);
    return good;
}

// Where Microsoft's installer of row `i` is downloaded to.
std::filesystem::path InstallerFile(int i)
{
    wchar_t temp[MAX_PATH]{};
    GetTempPathW(MAX_PATH, temp);
    return std::filesystem::path(temp) / (i == RowVisual ? L"rockstche-vc_redist.x64.exe" : L"rockstche-dxwebsetup.exe");
}

// Microsoft's installer: downloaded (wParam + 100 in the answer: got), or, `run`,
// opened (its own window asks the rest) and waited for.
DWORD WINAPI RunInstaller(LPVOID parameter)
{
    std::unique_ptr<InstallerJob> job(static_cast<InstallerJob*>(parameter));
    auto* result = new std::wstring;
    WPARAM answer = static_cast<WPARAM>(job->part);
    if (!job->run) {
        DownloadProgress progress(job->window, PartProgress);
        DeleteFileW(job->file.c_str());
        if (FAILED(URLDownloadToFileW(nullptr, job->url.c_str(), job->file.c_str(), 0, &progress))) {
            *result = L"Não consegui baixar: " + job->name + L". Confira a internet e tente de novo.";
        } else {
            answer += 100;
            *result = L"Baixado: " + job->name + L". Clique em Instalar.";
        }
    } else {
        if (!SignedByMicrosoft(job->file)) {
            *result = L"O arquivo baixado não tem a assinatura da Microsoft, então não abri: " + job->name + L".";
        } else {
            SHELLEXECUTEINFOW run{sizeof(run)};
            run.fMask = SEE_MASK_NOCLOSEPROCESS;
            run.lpVerb = L"runas";
            run.lpFile = job->file.c_str();
            run.nShow = SW_SHOWNORMAL;
            if (!ShellExecuteExW(&run) || !run.hProcess) {
                *result = L"A instalação não foi aberta: " + job->name + L".";
            } else {
                WaitForSingleObject(run.hProcess, INFINITE);
                CloseHandle(run.hProcess);
                *result = L"O instalador fechou: " + job->name + L". Veja a situação na lista.";
            }
        }
        DeleteFileW(job->file.c_str());
    }
    PostMessageW(job->window, InstallerReady, answer, reinterpret_cast<LPARAM>(result));
    return 0;
}

// The button of row `i` (-1: everything that is missing).
void FetchPart(HWND window, int i)
{
    if (i == RowDriver) {
        ShellExecuteW(window, L"open", driverPage.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
        return;
    }
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Feche o jogo antes de instalar.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        return;
    }
    if (const auto* one = RuntimeOf(i)) {
        AskRuntime(window, *one);
        return;
    }
    if (i < 0 && !packageReady) {
        FetchEverything(window);
        return;
    }
    if (i < 0 || OfPackage(i)) {
        const bool install = packageReady;
        if (!install && MessageBoxW(window, L"Baixar o pacote do ROCKSTCHE no GitHub (cerca de 250 MB)?\n\n"
                                            L"Depois é só clicar em Instalar: entra só o que está faltando. "
                                            L"Saves, perfis e configurações ficam como estão.",
                                    L"ROCKSTCHE - componentes", MB_YESNO | MB_ICONQUESTION) != IDYES) return;
        if (install) {
            std::error_code error;
            std::filesystem::remove(LauncherFolder() / L"atualizacao-falhou.txt", error);
            packageReady = false;
        }
        partDownloading = L"Baixando o pacote do ROCKSTCHE";
        EnableWindow(GetDlgItem(window, FetchAllButton), FALSE);
        for (int row = 0; row < PartCount; ++row) {
            if (OfPackage(row)) EnableWindow(GetDlgItem(window, PartFirst + row), FALSE);
        }
        StartRepair(window, VerifyButton, MissingFiles(nullptr), install ? RepairStep::Install : RepairStep::Download);
        return;
    }
    const std::wstring name = parts[i].name;
    const bool install = installers.count(i) != 0;
    if (!install && MessageBoxW(window, (L"Baixar do site da Microsoft?\n\n" + name +
                                         L"\n\nDepois é só clicar em Instalar (o Windows vai pedir permissão de administrador).").c_str(),
                                L"ROCKSTCHE - componentes", MB_YESNO | MB_ICONQUESTION) != IDYES) return;
    installers.erase(i);
    partDownloading = L"Baixando " + name;
    auto* job = new InstallerJob{window, i == RowVisual ? VcRedistUrl : DirectXUrl, InstallerFile(i), name, i, install};
    EnableWindow(GetDlgItem(window, PartFirst + i), FALSE);
    SetStatus(window, install ? L"Instalando: " + name + L"..." : partDownloading + L"...", {});
    if (HANDLE thread = CreateThread(nullptr, 0, RunInstaller, job, 0, nullptr)) {
        CloseHandle(thread);
    } else {
        delete job;
        EnableWindow(GetDlgItem(window, PartFirst + i), TRUE);
    }
}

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

// Never trimmed: the game and this launcher, Windows' own desktop, sound,
// input and security, the console windows and Claude.
constexpr const wchar_t* NeverTrim[] = {
    L"ROCKSTCHE-motor.exe", L"ROCKSTCHE.exe", L"explorer.exe", L"dwm.exe", L"csrss.exe", L"winlogon.exe",
    L"audiodg.exe", L"MsMpEng.exe", L"NisSrv.exe", L"SecurityHealthService.exe", L"SecurityHealthSystray.exe",
    L"ctfmon.exe", L"TextInputHost.exe", L"conhost.exe", L"OpenConsole.exe", L"WindowsTerminal.exe",
    L"claude.exe", L"fontdrvhost.exe", L"sihost.exe", L"LogonUI.exe",
};

// Every other process of this session gives its memory back (Windows keeps
// it in the page file and brings it back when the program uses it): nothing
// is closed, nothing changes in Windows' settings. Returns the bytes freed.
size_t TrimEverything(DWORD gamePid)
{
    DWORD session = 0;
    if (!ProcessIdToSessionId(GetCurrentProcessId(), &session)) return 0;
    HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if (snapshot == INVALID_HANDLE_VALUE) return 0;
    PROCESSENTRY32W entry{sizeof(entry)};
    size_t freed = 0;
    if (Process32FirstW(snapshot, &entry)) {
        do {
            if (entry.th32ProcessID == gamePid || entry.th32ProcessID == GetCurrentProcessId()) continue;
            DWORD theirs = 0;
            if (!ProcessIdToSessionId(entry.th32ProcessID, &theirs) || theirs != session) continue;
            bool skip = false;
            for (const wchar_t* name : NeverTrim) {
                if (_wcsicmp(entry.szExeFile, name) == 0) { skip = true; break; }
            }
            if (skip) continue;
            HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, FALSE, entry.th32ProcessID);
            if (!process) continue;
            PROCESS_MEMORY_COUNTERS before{sizeof(before)};
            const bool measured = GetProcessMemoryInfo(process, &before, sizeof(before)) != 0;
            EmptyWorkingSet(process);
            PROCESS_MEMORY_COUNTERS after{sizeof(after)};
            if (measured && GetProcessMemoryInfo(process, &after, sizeof(after)) && after.WorkingSetSize < before.WorkingSetSize) {
                freed += before.WorkingSetSize - after.WorkingSetSize;
            }
            CloseHandle(process);
        } while (Process32NextW(snapshot, &entry));
    }
    CloseHandle(snapshot);
    return freed;
}

// While the game runs: the trim again every minute (programs grow back).
DWORD WINAPI KeepTrimming(void* game)
{
    const DWORD pid = GetProcessId(static_cast<HANDLE>(game));
    while (WaitForSingleObject(static_cast<HANDLE>(game), 60000) == WAIT_TIMEOUT) {
        TrimEverything(pid);
    }
    CloseHandle(static_cast<HANDLE>(game));
    return 0;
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
    const size_t all = TrimEverything(gamePid);
    StandbyLog(L"todos os outros programas da sessão enxugados: " + std::to_wstring(all >> 20) + L" MB de RAM liberados");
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
    SetStatus(window, L"Pasta do jogo salva.");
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
    SetStatus(window, L"Save importado. Já pode abrir o jogo.");
}

// The Kerosene mod menu comes in `mods` beside the launcher, where the engine
// loads every .dll and .asi. It is on unless the player turns it off. Off, it must not load and the player's
// own mods must: with nothing but Kerosene there the engine leaves the folder
// alone (RTCHE_SEM_MODS, the returned value); with other mods there only
// Kerosene.asi is put aside. On, it is put back, and the first time its settings
// come from settings-padrao.ini (an update never writes over the player's own).
// `missing`: on, but its files are not there.
bool PrepareModMenu(const std::filesystem::path& mods, bool on, bool& missing)
{
    namespace fs = std::filesystem;
    std::error_code error;
    const auto menu = mods / L"Kerosene.asi", aside = mods / L"Kerosene.asi.desligado";
    missing = false;
    if (on) {
        if (!fs::exists(menu, error) && fs::exists(aside, error)) {
            MoveFileExW(aside.c_str(), menu.c_str(), MOVEFILE_REPLACE_EXISTING);
        }
        missing = !fs::exists(menu, error) || !fs::exists(mods / L"ViceHook.dll", error);
        const auto settings = mods / L"Kerosene" / L"settings.ini";
        if (!fs::exists(settings, error)) {
            fs::copy_file(mods / L"Kerosene" / L"settings-padrao.ini", settings, error);
        }
        return false;
    }
    if (!fs::exists(menu, error) && !fs::exists(aside, error)) return false;
    // The engine's other mods folders too: RTCHE_SEM_MODS stops all of them.
    std::vector<fs::path> folders{mods, mods.parent_path().parent_path() / L"mods"};
    wchar_t local[MAX_PATH]{};
    if (GetEnvironmentVariableW(L"LOCALAPPDATA", local, MAX_PATH) > 0) folders.push_back(fs::path(local) / L"rockstche" / L"mods");
    bool others = false;
    for (const auto& folder : folders) {
        std::error_code none;
        for (auto it = fs::directory_iterator(folder, none); !none && it != fs::directory_iterator(); it.increment(none)) {
            const auto name = it->path().filename().wstring();
            const auto kind = it->path().extension().wstring();
            if (_wcsicmp(kind.c_str(), L".dll") != 0 && _wcsicmp(kind.c_str(), L".asi") != 0) continue;
            if (_wcsicmp(name.c_str(), L"Kerosene.asi") != 0 && _wcsicmp(name.c_str(), L"ViceHook.dll") != 0) others = true;
        }
    }
    if (others && fs::exists(menu, error)) {
        MoveFileExW(menu.c_str(), aside.c_str(), MOVEFILE_REPLACE_EXISTING);
    }
    return !others;
}

void Launch(HWND window, bool preload)
{
    const auto folder = LoadGameFolder();
    const auto game = folder / GameExe;
    const auto launcher = LauncherFolder();
    const auto victory = launcher / L"ROCKSTCHE-motor.exe";
    if (folder.empty() || !std::filesystem::is_regular_file(game)) {
        GoTo(window, 1, FolderSection);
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
    // Never chosen how to play ("Padrão"): ask once, so a player without a
    // controller does not start with the keyboard off.
    if (!preload) {
        for (int i = 0; i < SettingCount; ++i) {
            if (strcmp(Settings[i].key, "RTCHE_JOGO_ROCKSTCHE_MNK") != 0) continue;
            HWND combo = GetDlgItem(window, GraphicsFirst + i);
            if (SendMessageW(combo, CB_GETCURSEL, 0, 0) > 0) break;
            const int answer = MessageBoxW(window,
                L"Como você vai jogar?\n\n"
                L"Sim: mouse e teclado\n"
                L"Não: controle\n\n"
                L"Dá para trocar depois em Configurações → Controles → Começar com.",
                L"ROCKSTCHE", MB_YESNO | MB_ICONQUESTION);
            SendMessageW(combo, CB_SETCURSEL, answer == IDYES ? 1 : 2, 0);
            SetPropW(combo, L"Changed", reinterpret_cast<HANDLE>(1));
            break;
        }
    }
    SaveGraphics(window, data);
    if (!SetEnvironmentVariableW(L"VICTORY_HOME", data.c_str()) ||
        !SetEnvironmentVariableW(L"SCARLETT_PC_PROFILE", L"1")) {
        MessageBoxW(window, L"Não foi possível preparar o perfil do ROCKSTCHE.",
                    L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return;
    }
    // The card's maker, for the engine's default upscaler (DLSS on an RTX, FSR on the rest),
    // and its memory, for how far the textures keep their detail.
    {
        SetEnvironmentVariableW(L"RTCHE_GPU_NVIDIA", RtxCard() ? L"1" : nullptr);
        const unsigned long long vram = CardMemoryMB();
        SetEnvironmentVariableW(L"RTCHE_VRAM_MB", vram ? std::to_wstring(vram).c_str() : nullptr);
    }
    for (const wchar_t* name : {L"VICTORY_CONFIG", L"VICTORY_GAME_DIR", L"VICTORY_CACHE_DIR",
                               L"VICTORY_DATA_DIR", L"VICTORY_LOG", L"VICTORY_LOG_FILE",
                               L"VICTORY_FIDELITYFX_DIR", L"VICTORY_STREAMLINE_DIR"}) {
        SetEnvironmentVariableW(name, nullptr);
    }
    // The disk chosen for the shaders (Jogo e cache): the engine's cache
    // folder there; if that disk is gone, the profile folder's.
    {
        const auto disk = ProfileValue(ShaderDiskKey);
        std::error_code error;
        const auto shaders = ShaderFolder(disk);
        const bool there = !disk.empty() && std::filesystem::create_directories(shaders, error) | std::filesystem::is_directory(shaders, error);
        if (there || TrialProfile().empty()) SetEnvironmentVariableW(L"ROCKSTCHE_CACHE_DIR", there ? shaders.c_str() : nullptr);
        if (!disk.empty() && !there) {
            MessageBoxW(window, (L"O disco " + std::wstring(1, static_cast<wchar_t>(disk[0])) +
                                 L": escolhido para os shaders não está disponível. Desta vez eles ficam na pasta do usuário.").c_str(),
                        L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        }
        // Never prepared for this engine: said before the window that does it opens.
        if (!preload && !std::filesystem::exists(ShaderFolder(there ? disk : std::string()) / L"motor2" / L"preparado.txt", error) &&
            MessageBoxW(window, L"Na primeira vez, o ROCKSTCHE prepara os shaders do jogo para a sua placa.\n\n"
                                L"Uma janela mostra quanto falta (uns 10 minutos, mais num processador antigo). Depois o jogo abre sozinho. "
                                L"Nas próximas vezes ele abre direto.\n\nAbrir agora?",
                        L"ROCKSTCHE - primeira vez", MB_OKCANCEL | MB_ICONINFORMATION) != IDOK) {
            return;
        }
    }
    // A mod menu loader beside the engine runs before the engine's own code, so
    // what it reads comes from here: ROCKSTCHE_MODMENU, and the NAME=VALUE lines
    // of modmenu-env.txt beside the launcher ("{menu}" becomes the choice),
    // set with the mod menu on and cleared with it off. "[0] NAME=VALUE" is the
    // other way round: set with the mod menu off, cleared with it on.
    std::wstring modMenu = L"kerosene"; // never chosen: on
    const auto menuLine = ProfileValue("RTCHE_MODMENU");
    const bool modChosen = menuLine == "kerosene";
    if (!menuLine.empty()) modMenu = Wide(menuLine);
    // (Off; and ABRIR-MODO-SEGURO.cmd opens the game without it.)
    if (menuLine == "0" || GetEnvironmentVariableW(L"RTCHE_SEM_MODMENU", nullptr, 0) > 0) modMenu.clear();
    bool modOn = !preload && !modMenu.empty();
    bool menuMissing = false;
    const bool noMods = PrepareModMenu(LauncherFolder() / L"mods", modOn, menuMissing);
    if (menuMissing) modOn = false;
    SetEnvironmentVariableW(L"ROCKSTCHE_MODMENU", modOn ? modMenu.c_str() : nullptr);
    SetEnvironmentVariableW(L"RTCHE_SEM_MODS", noMods ? L"1" : nullptr);
    if (menuMissing && modChosen) {
        MessageBoxW(window, L"O Mod Menu está ligado, mas os arquivos do Kerosene não estão na pasta mods "
                            L"(o antivírus pode ter tirado). O jogo abre sem o menu.\n\n"
                            L"Para ter o menu, baixe de novo o pacote completo no GitHub.",
                    L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
    }
    {
        wchar_t self[MAX_PATH]{};
        GetModuleFileNameW(nullptr, self, MAX_PATH);
        std::ifstream lines(std::filesystem::path(self).parent_path() / L"modmenu-env.txt", std::ios::binary);
        for (std::string line; std::getline(lines, line);) {
            if (!line.empty() && line.back() == '\r') line.pop_back();
            // "[menu] NAME=VALUE": only for that choice.
            bool wanted = modOn;
            if (!line.empty() && line[0] == '[') {
                const auto close = line.find(']');
                if (close == std::string::npos) continue;
                const std::wstring tag(line.begin() + 1, line.begin() + close);
                if (tag == L"0") wanted = !modOn;
                else if (modOn && tag != modMenu) continue;
                line.erase(0, line.find_first_not_of(' ', close + 1));
            }
            const auto equals = line.find('=');
            if (line.empty() || line[0] == '#' || equals == std::string::npos) continue;
            const std::wstring name(line.begin(), line.begin() + equals);
            std::wstring value(line.begin() + equals + 1, line.end());
            if (const auto at = value.find(L"{menu}"); at != std::wstring::npos) value.replace(at, 6, modMenu);
            SetEnvironmentVariableW(name.c_str(), wanted ? value.c_str() : nullptr);
        }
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
                                   std::to_wstring(GetLastError()) +
                                   L"\n\nOs logs para análise ficam nesta pasta:\n" + (data / L"logs").wstring();
        MessageBoxW(window, error.c_str(), L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        return;
    }
    CloseHandle(process.hThread);
    if (preload && SetTimer(window, PreloadTimer, 500, nullptr)) {
        preloadProcess = process.hProcess;
        EnableWindow(GetDlgItem(window, PlayButton), FALSE);
        EnableWindow(GetDlgItem(window, PreloadButton), FALSE);
        EnableWindow(GetDlgItem(window, LinkShaders), FALSE);
        SetStatus(window, L"Pré-carregando. Acompanhe o progresso na janela de comandos.");
        return;
    }
    if (preload) {
        CloseHandle(process.hProcess);
        SetStatus(window, L"Acompanhe o pré-carregamento na janela de comandos.");
        return;
    }
    // Modo espera while the game runs; the launcher waits hidden and puts
    // everything back when the game closes.
    StandbyOn(process.dwProcessId);
    gameProcess = process.hProcess;
    HANDLE watched = nullptr;
    if (DuplicateHandle(GetCurrentProcess(), gameProcess, GetCurrentProcess(), &watched,
                        SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, FALSE, 0)) {
        HANDLE trimmer = CreateThread(nullptr, 0, KeepTrimming, watched, 0, nullptr);
        if (trimmer) CloseHandle(trimmer); else CloseHandle(watched);
    }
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

void RoundedRect(Gdiplus::GraphicsPath& path, float x, float y, float w, float h, float d)
{
    path.AddArc(x, y, d, d, 180, 90);
    path.AddArc(x + w - d, y, d, d, 270, 90);
    path.AddArc(x + w - d, y + h - d, d, d, 0, 90);
    path.AddArc(x, y + h - d, d, d, 90, 90);
    path.CloseFigure();
}

// The ROCKSTCHE mark (as rockstche-marca.ico): a dark card with the R, on a soft shadow.
Gdiplus::Color Mix(Gdiplus::Color a, Gdiplus::Color b, float t)
{
    auto m = [t](BYTE x, BYTE y) { return static_cast<BYTE>(x + (y - x) * t); };
    return Gdiplus::Color(m(a.GetA(), b.GetA()), m(a.GetR(), b.GetR()), m(a.GetG(), b.GetG()), m(a.GetB(), b.GetB()));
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
    // "Principal" is always there to pick, saves or not: picking it with none
    // starts the game from the beginning (a way back from the 70% test save).
    if (_wcsicmp(active.c_str(), DefaultProfile) != 0 &&
        std::none_of(others.begin(), others.end(), [](const std::wstring& n) { return _wcsicmp(n.c_str(), DefaultProfile) == 0; })) {
        others.push_back(DefaultProfile);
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


// Both lists of profiles (the play page's and the Perfis page's), the one in use first.
void FillProfiles(HWND window)
{
    const auto names = SaveProfiles();
    for (int id : {SaveProfileCombo, ProfilesCombo}) {
        HWND combo = GetDlgItem(window, id);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        for (const auto& name : names) {
            SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(name.c_str()));
        }
        SendMessageW(combo, CB_SETCURSEL, 0, 0);
    }
}

void DrawButton(const DRAWITEMSTRUCT& item);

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
    } else {
        // A new profile (or "Principal" never used): an empty saves folder, so the game starts from the
        // beginning.
        std::filesystem::create_directories(saves, error);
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
                             L"Usar esse perfil agora?\nPara pôr um save nele, use depois Perfis → Importar save.").c_str(),
                    L"ROCKSTCHE", MB_YESNO | MB_ICONQUESTION) == IDYES &&
        SwitchProfile(window, name)) {
        SetStatus(window, (L"Perfil de save: " + name + L".").c_str());
    }
    FillProfiles(window);
}

// ---------------------------------------------------------------------------
// The window: a bar with the mark and the tabs, the page, and a bar at the
// bottom with what happened last and "Abrir jogo".

Gdiplus::Color Gc(COLORREF c, BYTE alpha = 255)
{
    return Gdiplus::Color(alpha, GetRValue(c), GetGValue(c), GetBValue(c));
}

// `text` in `box`: weight 0 regular, 1 semibold, 2 bold, 3 black.
void Txt(Gdiplus::Graphics& g, const std::wstring& text, Gdiplus::RectF box, float size, int weight, COLORREF colour,
         Gdiplus::StringAlignment across = Gdiplus::StringAlignmentNear,
         Gdiplus::StringAlignment down = Gdiplus::StringAlignmentNear, bool wrap = false)
{
    static const wchar_t* const names[] = {L"Segoe UI", L"Segoe UI Semibold", L"Segoe UI", L"Segoe UI Black"};
    Gdiplus::FontFamily family(names[weight]);
    Gdiplus::FontFamily plain(L"Segoe UI");
    const bool found = family.GetLastStatus() == Gdiplus::Ok;
    const int style = weight == 2 || (!found && weight > 0) ? Gdiplus::FontStyleBold : Gdiplus::FontStyleRegular;
    Gdiplus::Font font(found ? &family : &plain, size, style, Gdiplus::UnitPixel);
    Gdiplus::StringFormat format;
    format.SetAlignment(across);
    format.SetLineAlignment(down);
    format.SetTrimming(Gdiplus::StringTrimmingEllipsisCharacter);
    if (!wrap) format.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);
    Gdiplus::SolidBrush brush(Gc(colour));
    g.DrawString(text.c_str(), -1, &font, box, &format, &brush);
}

void Fill(Gdiplus::Graphics& g, COLORREF colour, float x, float y, float w, float h)
{
    Gdiplus::SolidBrush brush(Gc(colour));
    g.FillRectangle(&brush, x, y, w, h);
}

void Card(Gdiplus::Graphics& g, float x, float y, float w, float h, COLORREF colour = CardBack)
{
    Gdiplus::GraphicsPath shape;
    RoundedRect(shape, x, y, w, h, 12.0f);
    Gdiplus::SolidBrush brush(Gc(colour));
    g.FillPath(&brush, &shape);
    Gdiplus::Pen edge(Gc(LineColour), 1.0f);
    g.DrawPath(&edge, &shape);
}

// A short bar in the brand gradient, upright (the marks beside titles).
void Accent(Gdiplus::Graphics& g, float x, float y, float w, float h)
{
    Gdiplus::LinearGradientBrush brush(Gdiplus::PointF(0, y), Gdiplus::PointF(0, y + h), Gc(RGB(237, 28, 36)), Gc(Amber));
    g.FillRectangle(&brush, x, y, w, h);
}

// How wide `text` comes out in one line, drawn by [`Txt`].
float TextWidth(Gdiplus::Graphics& g, const std::wstring& text, float size, int weight)
{
    static const wchar_t* const names[] = {L"Segoe UI", L"Segoe UI Semibold", L"Segoe UI", L"Segoe UI Black"};
    Gdiplus::FontFamily family(names[weight]);
    Gdiplus::FontFamily plain(L"Segoe UI");
    const bool found = family.GetLastStatus() == Gdiplus::Ok;
    Gdiplus::Font font(found ? &family : &plain, size, weight == 2 || (!found && weight > 0) ? Gdiplus::FontStyleBold : Gdiplus::FontStyleRegular, Gdiplus::UnitPixel);
    Gdiplus::StringFormat format;
    format.SetFormatFlags(Gdiplus::StringFormatFlagsNoWrap);
    Gdiplus::RectF box;
    g.MeasureString(text.c_str(), -1, &font, Gdiplus::PointF(0, 0), &format, &box);
    return box.Width;
}

// "NOVO", beside what this version brings.
void NewMark(Gdiplus::Graphics& g, float x, float y)
{
    Gdiplus::GraphicsPath pill;
    RoundedRect(pill, x, y, 40, 15, 7.0f);
    Gdiplus::SolidBrush back(Gc(RGB(42, 30, 22)));
    g.FillPath(&back, &pill);
    Gdiplus::Pen edge(Gc(Amber, 130), 1.0f);
    g.DrawPath(&edge, &pill);
    Txt(g, L"NOVO", Gdiplus::RectF(x, y, 41, 16), 9.5f, 1, Amber, Gdiplus::StringAlignmentCenter, Gdiplus::StringAlignmentCenter);
}

// What a setting never chosen shows.
std::wstring DefaultLabel(const GraphicSetting& setting)
{
    if (setting.first) return setting.first;
    for (int k = 0; setting.usual && k < setting.count; ++k) {
        if (strcmp(setting.options[k].value, setting.usual) == 0) return setting.options[k].label;
    }
    return L"Padrão";
}

// The monitors connected: the name each has in Windows, and its device path, which the
// engine's "Monitor do jogo" takes.
std::vector<Entry> Monitors()
{
    const auto lower = [](std::wstring text) {
        std::transform(text.begin(), text.end(), text.begin(), [](wchar_t c) { return static_cast<wchar_t>(std::towlower(c)); });
        return text;
    };
    std::map<std::wstring, std::wstring> names;
    UINT32 pathCount = 0, modeCount = 0;
    if (GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &pathCount, &modeCount) == ERROR_SUCCESS) {
        std::vector<DISPLAYCONFIG_PATH_INFO> paths(pathCount);
        std::vector<DISPLAYCONFIG_MODE_INFO> modes(modeCount);
        if (QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &pathCount, paths.data(), &modeCount, modes.data(), nullptr) == ERROR_SUCCESS) {
            for (UINT32 i = 0; i < pathCount; ++i) {
                DISPLAYCONFIG_TARGET_DEVICE_NAME name{};
                name.header.type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
                name.header.size = sizeof(name);
                name.header.adapterId = paths[i].targetInfo.adapterId;
                name.header.id = paths[i].targetInfo.id;
                if (DisplayConfigGetDeviceInfo(&name.header) == ERROR_SUCCESS) names[lower(name.monitorDevicePath)] = name.monitorFriendlyDeviceName;
            }
        }
    }
    std::vector<Entry> list;
    DISPLAY_DEVICEW output{sizeof(output)};
    for (DWORD i = 0; EnumDisplayDevicesW(nullptr, i, &output, 0); ++i) {
        DISPLAY_DEVICEW monitor{sizeof(monitor)};
        if ((output.StateFlags & DISPLAY_DEVICE_ATTACHED_TO_DESKTOP) && EnumDisplayDevicesW(output.DeviceName, 0, &monitor, EDD_GET_DEVICE_INTERFACE_NAME)) {
            std::wstring label = names[lower(monitor.DeviceID)];
            if (label.empty()) label = monitor.DeviceString;
            DEVMODEW mode{};
            mode.dmSize = sizeof(mode);
            if (EnumDisplaySettingsW(output.DeviceName, ENUM_CURRENT_SETTINGS, &mode)) {
                label += L" (" + std::to_wstring(mode.dmPelsWidth) + L" × " + std::to_wstring(mode.dmPelsHeight) + L")";
            }
            list.push_back({label, Utf8(monitor.DeviceID)});
        }
        output = DISPLAY_DEVICEW{sizeof(output)};
    }
    return list;
}

// What setting `i` is set to now, as its list shows it.
std::wstring Chosen(HWND window, int i)
{
    const auto selected = SendDlgItemMessageW(window, GraphicsFirst + i, CB_GETCURSEL, 0, 0);
    return selected >= 0 && static_cast<size_t>(selected) < Lists[i].size() ? Lists[i][static_cast<size_t>(selected)].label : DefaultLabel(Settings[i]);
}

// Every setting's list with what the profile says, the game's F10 choices taken in.
void FillSettings(HWND window)
{
    sincronia::Values saved;
    try { TakeGameChoices(); } catch (const std::exception&) {} // (No profile until the first run.)
    try { saved = sincronia::Read(LinesOf(ProfileFolder() / L"scarlett-pc-settings.txt")); } catch (const std::exception&) {}
    const auto monitors = Monitors();
    for (int i = 0; i < SettingCount; ++i) {
        const auto& setting = Settings[i];
        const std::string key = setting.key;
        auto& list = Lists[i];
        list.clear();
        if (setting.first) list.push_back({setting.first, "", true});
        for (int k = 0; k < setting.count; ++k) list.push_back({setting.options[k].label, setting.options[k].value});
        if (key == "RTCHE_VAR_DISPLAY") list.insert(list.end(), monitors.begin(), monitors.end());

        std::string now = sincronia::Of(saved, key);
        if (key.rfind(KeysMark, 0) == 0) {
            try { now = KeysValue(key.substr(KeysMark.size())); } catch (const std::exception&) {}
        }
        if (now.empty() && setting.usual) now = setting.usual;
        size_t selected = 0;
        if (!now.empty()) {
            // (The same value in other words, "1.0" and "1", is the list's.)
            const auto fit = sincronia::Fit(ValuesOf(setting), now);
            const auto at = std::find_if(list.begin(), list.end(), [&](const Entry& entry) {
                return !entry.none && (entry.value == fit || _stricmp(entry.value.c_str(), now.c_str()) == 0);
            });
            if (at == list.end()) {
                // Chosen in the game and in none of the entries: one of its own, last.
                auto shown = Wide(now);
                if (key == "RTCHE_RESOLUCAO" && shown.find(L'x') != std::wstring::npos) shown.replace(shown.find(L'x'), 1, L" × ");
                list.push_back({key == "RTCHE_VAR_DISPLAY" ? std::wstring(L"Monitor que não está ligado agora") : shown + L" (F10)", now});
                selected = list.size() - 1;
            } else {
                selected = static_cast<size_t>(at - list.begin());
            }
        }
        HWND combo = GetDlgItem(window, GraphicsFirst + i);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        for (const auto& entry : list) SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(entry.label.c_str()));
        SendMessageW(combo, CB_SETCURSEL, selected, 0);
        RemovePropW(combo, L"Changed");
    }
}

int SettingIndex(const char* key)
{
    for (int i = 0; i < SettingCount; ++i) {
        if (strcmp(Settings[i].key, key) == 0) return i;
    }
    return 0;
}

bool GameFolderFound(std::filesystem::path* where = nullptr)
{
    try {
        const auto folder = LoadGameFolder();
        if (where) *where = folder;
        return !folder.empty() && std::filesystem::is_regular_file(folder / GameExe);
    } catch (const std::exception&) {
        return false;
    }
}

// A list's entry without what it has in brackets.
std::wstring Plain(const std::wstring& label)
{
    if (label.rfind(L"Automático: ", 0) == 0) return L"Automático";
    return label.substr(0, label.find(L" ("));
}

// The size and the upscaler's quality in one line.
std::wstring Scene(HWND window)
{
    return Plain(Chosen(window, SettingIndex("RTCHE_RESOLUCAO"))) + L" " + Plain(Chosen(window, SettingIndex("RTCHE_QUALIDADE")));
}

void PaintPlay(HWND window, Gdiplus::Graphics& g)
{
    const float w = static_cast<float>(ClientW);
    if (banner && banner->GetLastStatus() == Gdiplus::Ok) {
        g.DrawImage(banner.get(), Gdiplus::Rect(0, TopH, ClientW, BannerH));
    } else {
        Gdiplus::LinearGradientBrush sky(Gdiplus::PointF(0, TopH), Gdiplus::PointF(0, TopH + BannerH), Gc(RGB(20, 13, 43)), Gc(RGB(255, 106, 61)));
        g.FillRectangle(&sky, 0.0f, static_cast<float>(TopH), w, static_cast<float>(BannerH));
        DrawBrandText(g, L"ROCKSTCHE", w / 2 - 300, TopH + 130.0f, 96.0f, 4.0f);
    }
    const float top = static_cast<float>(TopH + BannerH);
    Fill(g, StripBack, 0, top, w, static_cast<float>(BottomY) - top);
    Fill(g, LineColour, 0, top, w, 1);
    const float column = w / 4;
    for (int k = 1; k < 4; ++k) {
        Fill(g, LineColour, column * k, top + 18, 1, static_cast<float>(BottomY) - top - 36);
    }
    const wchar_t* heads[] = {L"PERFIL DE SAVE", L"TELA E RENDERIZAÇÃO", L"SHADERS E CACHE", L"PASTA DO JOGO"};
    for (int k = 0; k < 4; ++k) {
        Txt(g, heads[k], Gdiplus::RectF(column * k + 24, top + 18, column - 150, 18), 11.5f, 1, Dim);
    }
    // Perfil de save: the list is a control; a word under it.
    Txt(g, L"Cada perfil tem o próprio save.", Gdiplus::RectF(24, top + 96, column - 48, 18), 12.5f, 0, Dim);
    // Tela e renderização.
    float x = column + 24;
    // (A long pair of them, "3440 × 1440 Ultra Qualidade", in smaller letters: whole.)
    const std::wstring scene = Scene(window);
    const float room = column - 48, wide = TextWidth(g, scene, 18.0f, 1);
    Txt(g, scene, Gdiplus::RectF(x, top + 46, column - 40, 26), wide > room ? (std::max)(13.0f, 18.0f * room / wide) : 18.0f, 1, Foreground);
    Txt(g, L"Geração de quadros: " + Plain(Chosen(window, SettingIndex("RTCHE_FG"))), Gdiplus::RectF(x, top + 78, column - 48, 18), 12.5f, 0, Grey);
    Txt(g, L"Limite: " + Plain(Chosen(window, SettingIndex("RTCHE_FPS"))) + L"  ·  " + Plain(Chosen(window, SettingIndex("RTCHE_WINDOW"))),
        Gdiplus::RectF(x, top + 98, column - 48, 18), 12.5f, 0, Grey);
    Txt(g, L"Perfil: " + Plain(Chosen(window, SettingIndex("RTCHE_CONSOLE"))), Gdiplus::RectF(x, top + 118, column - 48, 18), 12.5f, 0, Grey);
    // Shaders.
    x = column * 2 + 24;
    Txt(g, L"Pré-carregar antes de jogar", Gdiplus::RectF(x, top + 46, column - 48, 26), 18.0f, 1, Foreground);
    Txt(g, L"Depois de atualizar o ROCKSTCHE ou o driver de vídeo, para não travar na primeira partida.",
        Gdiplus::RectF(x, top + 78, column - 48, 64), 12.5f, 0, Grey, Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);
    // Pasta do jogo.
    x = column * 3 + 24;
    std::filesystem::path folder;
    const bool found = GameFolderFound(&folder);
    Txt(g, found ? L"Encontrada" : L"Não escolhida", Gdiplus::RectF(x, top + 46, column - 48, 26), 18.0f, 1, found ? Green : Amber);
    Txt(g, found ? folder.wstring() : L"Escolha a pasta do game_scarlett_master.exe.",
        Gdiplus::RectF(x, top + 78, column - 48, 64), 12.5f, 0, Grey, Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);
}

// What of the page shown is scrolled: its first row seen, how many it has and shows, and
// how high each is. `at` null: nothing.
struct Rows { int* at; int count; int shown; int height; };
Rows Scrolled()
{
    if (currentPage == 1) return {&sectionAt[currentSection], RowsOf(currentSection), RowsShown, RowH};
    if (currentPage == 3) return {&partsAt, PartCount, PartsShown, PartH};
    return {nullptr, 0, 0, 0};
}

// The bar that says where the page is, at its right edge, and its thumb: where on it, how high.
constexpr float TrackX = ClientW - 22.0f;
struct Track { float height, thumb, y; };
Track TrackOf(const Rows& rows)
{
    const float height = static_cast<float>(rows.shown * rows.height - 6);
    const float thumb = (std::max)(40.0f, height * rows.shown / rows.count);
    return {height, thumb, RowsTop + (height - thumb) * *rows.at / (rows.count - rows.shown)};
}

void PaintTrack(Gdiplus::Graphics& g)
{
    const auto rows = Scrolled();
    if (!rows.at || rows.count <= rows.shown) return;
    const auto track = TrackOf(rows);
    Gdiplus::GraphicsPath groove, thumb;
    RoundedRect(groove, TrackX, static_cast<float>(RowsTop), 7, track.height, 7.0f);
    Gdiplus::SolidBrush back(Gc(RGB(20, 29, 38)));
    g.FillPath(&back, &groove);
    RoundedRect(thumb, TrackX, track.y, 7, track.thumb, 7.0f);
    Gdiplus::SolidBrush front(Gc(RGB(92, 110, 126)));
    g.FillPath(&front, &thumb);
}

// "1 a 6 de 24".
std::wstring RowsSeen()
{
    const auto rows = Scrolled();
    return std::to_wstring(*rows.at + 1) + L" a " + std::to_wstring((std::min)(rows.count, *rows.at + rows.shown)) + L" de " + std::to_wstring(rows.count);
}

void PaintSettings(Gdiplus::Graphics& g)
{
    const float bottom = static_cast<float>(BottomY);
    Fill(g, SideBack, 0, TopH, SideW, bottom - TopH);
    Fill(g, LineColour, SideW - 1.0f, TopH, 1, bottom - TopH);
    Txt(g, L"CONFIGURAÇÃO", Gdiplus::RectF(24, TopH + 22.0f, SideW - 48.0f, 18), 11.5f, 1, Dim);
    // At the foot of the list: when the choices count.
    Accent(g, 24, bottom - 92, 3, 16);
    Txt(g, L"QUANDO VALE", Gdiplus::RectF(34, bottom - 94, SideW - 58.0f, 18), 11.5f, 1, Orange);
    Txt(g, L"Ao abrir o jogo. No jogo, o F10 muda as mesmas opções.",
        Gdiplus::RectF(24, bottom - 70, SideW - 48.0f, 60), 12.5f, 0, Grey, Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);

    const auto& section = Sections[currentSection];
    const float left = SideW + 36.0f, right = ClientW - 36.0f;
    Txt(g, section.title, Gdiplus::RectF(left, TopH + 20.0f, 400, 22), 14.0f, 1, Orange);
    const bool idle = currentSection == 3 && !RtxCard();
    Txt(g, idle ? L"Só para placas GeForce RTX. Este PC não tem uma, então nada aqui muda o jogo" : section.subtitle,
        Gdiplus::RectF(left + 200, TopH + 22.0f, right - left - 200, 20), 12.5f, 0, idle ? Amber : Dim, Gdiplus::StringAlignmentFar);
    Fill(g, LineColour, left, TopH + 54.0f, right - left, 1);

    const int first = sectionAt[currentSection];
    auto row = [&](int r, const wchar_t* label, const wchar_t* help, bool fresh) {
        if (r < first || r >= first + RowsShown) return;
        const float y = static_cast<float>(RowsTop + (r - first) * RowH);
        Txt(g, label, Gdiplus::RectF(left, y + 12, 460, 22), 15.5f, 1, Foreground);
        if (fresh) NewMark(g, left + TextWidth(g, label, 15.5f, 1) + 4, y + 16);
        Txt(g, help, Gdiplus::RectF(left, y + 36, 470, 36), 12.5f, 0, Grey, Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);
        Fill(g, LineColour, left, y + 75, right - left, 1);
    };
    if (currentSection == FolderSection) {
        row(0, L"Pasta do jogo", L"A pasta que tem o game_scarlett_master.exe.", false);
        row(1, L"Shaders", L"Prepara os shaders antes de jogar. Faça depois de atualizar o ROCKSTCHE ou o driver de vídeo.", false);
        row(2, L"Registros das partidas", L"Os logs de cada partida: servem para achar a causa de travadas.", false);
        row(3, L"Verificar e corrigir", L"Confere arquivos, pasta do jogo e ajustes do Windows. Corrige sozinho o que for simples e diz o que você precisa fazer.", false);
        row(4, L"Disco dos shaders", L"Onde ficam os shaders prontos (alguns GB). Num SSD com espaço livre o jogo trava menos. Ao trocar, dá para mover os que já existem.", false);
        return;
    }
    for (int i = 0; i < SettingCount; ++i) {
        if (Settings[i].section == currentSection) row(SettingRow(i), Settings[i].label, Settings[i].help, Settings[i].fresh && !section.fresh);
    }
    PaintTrack(g);
    if (RowsOf(currentSection) > RowsShown) {
        Txt(g, RowsSeen() + L"  ·  role a roda do mouse para ver mais", Gdiplus::RectF(left, static_cast<float>(RowsTop + RowsShown * RowH + 3), right - left, 18), 12.0f, 0, Dim);
    }
}

void PaintProfiles(Gdiplus::Graphics& g)
{
    const float left = 40.0f;
    Accent(g, left, TopH + 30.0f, 3, 18);
    Txt(g, L"PERFIS DE SAVE", Gdiplus::RectF(left + 12, TopH + 28.0f, 400, 22), 14.0f, 1, Orange);
    Txt(g, L"Cada perfil guarda um save inteiro, com o salvamento automático do jogo. Assim duas pessoas jogam no mesmo PC sem uma apagar o progresso da outra.",
        Gdiplus::RectF(left, TopH + 62.0f, 540, 60), 13.5f, 0, Grey, Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);
    Txt(g, L"Perfil em uso", Gdiplus::RectF(left, TopH + 134.0f, 360, 20), 13.5f, 1, Foreground);

    const float x = 640.0f, y = TopH + 28.0f, w = ClientW - 40.0f - x, h = 300.0f;
    Card(g, x, y, w, h);
    Txt(g, L"COMO FUNCIONA", Gdiplus::RectF(x + 24, y + 20, w - 48, 18), 11.5f, 1, Dim);
    const wchar_t* lines[] = {
        L"Trocar de perfil só muda pastas de lugar: nada é copiado nem apagado.",
        L"Um perfil novo começa sem save, do início do jogo.",
        L"Importar save traz o save de outro launcher. O save atual vira um backup ao lado.",
        L"Feche o jogo antes de trocar de perfil ou importar.",
    };
    for (int i = 0; i < 4; ++i) {
        const float ly = y + 54 + i * 58.0f;
        Accent(g, x + 24, ly + 5, 3, 12);
        Txt(g, lines[i], Gdiplus::RectF(x + 38, ly, w - 62, 52), 13.0f, 0, Foreground, Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);
    }
}

void PaintParts(Gdiplus::Graphics& g)
{
    const float left = 40.0f, right = ClientW - 40.0f;
    Accent(g, left, TopH + 22.0f, 3, 18);
    Txt(g, L"COMPONENTES", Gdiplus::RectF(left + 12, TopH + 20.0f, 400, 22), 14.0f, 1, Orange);
    Txt(g, L"O que o jogo precisa ou pode usar neste PC.  ·  " + RowsSeen() + L", role para ver mais", Gdiplus::RectF(left + 140, TopH + 21.0f, 540, 20), 13.0f, 0, Grey);
    for (int i = partsAt; i < static_cast<int>(parts.size()) && i < partsAt + PartsShown; ++i) {
        const auto& part = parts[i];
        const float y = static_cast<float>(RowsTop + (i - partsAt) * PartH);
        Card(g, left, y, right - left, 53);
        const COLORREF colour = part.state == PartState::Ok ? Green : part.state == PartState::Missing ? RGB(237, 84, 84)
                              : part.state == PartState::Old ? Amber : Grey;
        Gdiplus::SolidBrush dot(Gc(colour));
        g.FillEllipse(&dot, left + 20, y + 22, 9.0f, 9.0f);
        Txt(g, part.name, Gdiplus::RectF(left + 44, y + 8, 560, 20), 14.5f, 1, Foreground);
        Txt(g, part.about, Gdiplus::RectF(left + 44, y + 29, 620, 18), 12.5f, 0, Grey);
        Txt(g, part.shown, Gdiplus::RectF(right - 440, y + 16, 270, 20), 13.5f, 1, colour, Gdiplus::StringAlignmentFar);
    }
    PaintTrack(g);
}

void Paint(HWND window, HDC target)
{
    HDC dc = CreateCompatibleDC(target);
    HBITMAP bitmap = CreateCompatibleBitmap(target, ClientW, ClientH);
    const auto previous = SelectObject(dc, bitmap);
    { RECT all{0, 0, ClientW, ClientH}; FillRect(dc, &all, backgroundBrush); }
    {
        Gdiplus::Graphics g(dc);
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        g.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHalf);
        g.SetTextRenderingHint(Gdiplus::TextRenderingHintClearTypeGridFit);
        g.SetInterpolationMode(Gdiplus::InterpolationModeHighQualityBicubic);
        const float w = static_cast<float>(ClientW);
        Fill(g, Background, 0, 0, w, static_cast<float>(ClientH));

        // The bar at the top: mark, version, the card's name.
        Fill(g, BarBack, 0, 0, w, TopH);
        Fill(g, LineColour, 0, TopH - 1.0f, w, 1);
        g.SetTextRenderingHint(Gdiplus::TextRenderingHintAntiAliasGridFit);
        const float end = DrawBrandText(g, L"ROCKSTCHE", 22, 9, 26.0f, 1.5f);
        g.SetTextRenderingHint(Gdiplus::TextRenderingHintClearTypeGridFit);
        Txt(g, appVersion.empty() ? std::wstring(Version) : L"v" + appVersion, Gdiplus::RectF(end + 14, 21, 70, 18), 12.0f, 1, Grey);
        if (githubStars >= 0) {
            // The project's stars on GitHub: a pill, a click opens the page.
            starsBox = Gdiplus::RectF(w - 146, 14, 128, 28);
            Gdiplus::GraphicsPath pill;
            RoundedRect(pill, starsBox.X, starsBox.Y, starsBox.Width, starsBox.Height, 14.0f);
            Gdiplus::SolidBrush pillBack(Gc(RGB(42, 30, 22)));
            g.FillPath(&pillBack, &pill);
            Gdiplus::Pen pillLine(Gc(Amber, 150), 1.0f);
            g.DrawPath(&pillLine, &pill);
            Txt(g, StarsText(githubStars), starsBox, 12.0f, 1, Amber,
                Gdiplus::StringAlignmentCenter, Gdiplus::StringAlignmentCenter);
        }
        if (!gpuName.empty()) {
            Gdiplus::SolidBrush dot(Gc(RGB(237, 28, 36)));
            g.FillEllipse(&dot, w - 292, 25.0f, 7.0f, 7.0f);
            Txt(g, gpuName, Gdiplus::RectF(w - 278, 17, githubStars >= 0 ? 124.0f : 256.0f, 22), 13.0f, 1, Foreground);
        }

        if (currentPage == 0) PaintPlay(window, g);
        else if (currentPage == 1) PaintSettings(g);
        else if (currentPage == 2) PaintProfiles(g);
        else PaintParts(g);

        // The bar at the bottom: what happened last.
        const float bottom = static_cast<float>(BottomY);
        Fill(g, BarBack, 0, bottom, w, ClientH - bottom);
        Fill(g, LineColour, 0, bottom, w, 1);
        const bool found = GameFolderFound();
        const std::wstring title = !statusTitle.empty() ? statusTitle : found ? L"PRONTO PARA JOGAR" : L"ESCOLHA A PASTA DO JOGO";
        Accent(g, 24, bottom + 26, 4, 38);
        Txt(g, title, Gdiplus::RectF(42, bottom + 16, 425, 22), 14.5f, 2, found || !statusTitle.empty() ? Foreground : Amber);
        // Two lines: the buttons begin at 482.
        Txt(g, statusText, Gdiplus::RectF(42, bottom + 38, 425, 40), 13.0f, 0, Grey,
            Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentNear, true);
    }
    BitBlt(target, 0, 0, ClientW, ClientH, dc, 0, 0, SRCCOPY);
    SelectObject(dc, previous);
    DeleteObject(bitmap);
    DeleteDC(dc);
}

void SetStatus(HWND window, const std::wstring& text, const std::wstring& title)
{
    statusText = text;
    statusTitle = title;
    RECT bar{0, BottomY, ClientW, ClientH};
    InvalidateRect(window, &bar, FALSE);
}

// ---------------------------------------------------------------------------
// "Configurar para este PC": looks at the card, its memory, the processor, the RAM
// and the screen, and sets what `recomendado.h` advises for them, in the launcher's
// profile (the engine gives it to F10's file). Shown first, done only on a yes, and what
// stood before is kept, to go back to. Everything stays free to change afterwards.

std::filesystem::path BeforeAdvice() { return ProfileFolder() / L"antes-do-recomendado.txt"; }

recomendado::Pc ThisPc()
{
    recomendado::Pc pc;
    IDXGIFactory1* factory = nullptr;
    if (SUCCEEDED(CreateDXGIFactory1(__uuidof(IDXGIFactory1), reinterpret_cast<void**>(&factory)))) {
        IDXGIAdapter1* adapter = nullptr;
        for (UINT i = 0; factory->EnumAdapters1(i, &adapter) != DXGI_ERROR_NOT_FOUND; ++i) {
            DXGI_ADAPTER_DESC1 desc{};
            const bool read = SUCCEEDED(adapter->GetDesc1(&desc));
            adapter->Release();
            if (!read || (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE)) continue;
            const unsigned long long mb = static_cast<unsigned long long>(desc.DedicatedVideoMemory) >> 20;
            if (pc.card.empty() || mb > pc.cardMB) {
                pc.card = desc.Description;
                pc.cardMB = mb;
            }
        }
        factory->Release();
    }
    wchar_t name[128]{};
    DWORD size = sizeof(name) - sizeof(wchar_t);
    if (RegGetValueW(HKEY_LOCAL_MACHINE, L"HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", L"ProcessorNameString",
                     RRF_RT_REG_SZ, nullptr, name, &size) == ERROR_SUCCESS) {
        pc.processor = name;
        while (!pc.processor.empty() && pc.processor.back() == L' ') pc.processor.pop_back();
    }
    pc.threads = GetActiveProcessorCount(ALL_PROCESSOR_GROUPS);
    MEMORYSTATUSEX memory{sizeof(memory)};
    if (GlobalMemoryStatusEx(&memory)) pc.ramMB = memory.ullTotalPhys >> 20;
    DEVMODEW mode{};
    mode.dmSize = sizeof(mode);
    if (EnumDisplaySettingsW(nullptr, ENUM_CURRENT_SETTINGS, &mode)) {
        pc.width = static_cast<int>(mode.dmPelsWidth);
        pc.height = static_cast<int>(mode.dmPelsHeight);
        pc.hz = static_cast<int>(mode.dmDisplayFrequency);
    }
    return pc;
}

// What each of `picks` stands at now, in the same order.
std::vector<recomendado::Pick> StandingAt(const std::vector<recomendado::Pick>& picks)
{
    const auto lines = sincronia::Read(LinesOf(ProfileFolder() / L"scarlett-pc-settings.txt"));
    std::vector<recomendado::Pick> now;
    for (const auto& pick : picks) now.push_back({pick.key, sincronia::Of(lines, pick.key)});
    return now;
}

void SetPicks(const std::vector<recomendado::Pick>& picks)
{
    const auto profile = ProfileFolder() / L"scarlett-pc-settings.txt";
    const auto old = LinesOf(profile);
    auto lines = sincronia::Read(old);
    for (const auto& pick : picks) {
        if (pick.value.empty()) lines.erase(pick.key);
        else lines[pick.key] = pick.value;
    }
    if (const auto now = sincronia::Rewrite(old, lines); now != old) WriteLines(profile, now, "\r\n");
}

int AskAdvice(HWND window, const std::wstring& text, UINT kind)
{
    return MessageBoxW(window, text.c_str(), L"ROCKSTCHE - configurar para este PC", kind);
}

// A choice in the words of the lists.
std::wstring AdviceWord(const recomendado::Pick& pick)
{
    for (const auto& setting : Settings) {
        if (pick.key != setting.key) continue;
        for (int k = 0; k < setting.count; ++k) {
            if (pick.value == setting.options[k].value) return Plain(setting.options[k].label);
        }
        return pick.value.empty() ? Plain(DefaultLabel(setting)) : Wide(pick.value);
    }
    static const std::map<std::string, std::wstring> words = {{"", L"do jogo"}, {"low", L"baixo"}, {"medium", L"médio"}, {"high", L"alto"}, {"ultra", L"ultra"}};
    const auto at = words.find(pick.value);
    return at != words.end() ? at->second : Wide(pick.value);
}

void ConfigureForThisPc(HWND window)
{
    if (VictoryIsRunning()) {
        AskAdvice(window, L"Feche o jogo antes de configurar.", MB_OK | MB_ICONINFORMATION);
        return;
    }
    SaveGraphics(window, ProfileFolder());
    FillSettings(window); // F10's choices taken in, so that both say the same
    const auto pc = ThisPc();
    const auto tier = recomendado::TierOf(pc.card);
    const auto picks = recomendado::For(pc, ProfileValue("RTCHE_FG"));
    const auto now = StandingAt(picks);
    static const std::map<std::string, std::wstring> names = {
        {"RTCHE_UPSCALER", L"Upscaler"}, {"RTCHE_CONSOLE", L"Perfil do console"}, {"RTCHE_TEXTURAS", L"Memória de texturas"},
        {"RTCHE_FG", L"Geração de quadros"}, {"RTCHE_OPCAO_texture_detail", L"Detalhe das texturas"},
        {"RTCHE_OPCAO_crowd_density", L"Pessoas na rua"}, {"RTCHE_OPCAO_traffic_density", L"Carros na rua"},
        {"RTCHE_OPCAO_draw_scale", L"Distância de desenho"}, {"RTCHE_OPCAO_directional_shadow_quality", L"Sombras do sol"},
        {"RTCHE_OPCAO_local_shadow_quality", L"Sombras das luzes"}, {"RTCHE_OPCAO_shadow_grass_shadows", L"Sombras da grama"}};
    std::vector<recomendado::Pick> set, before;
    std::wstring list, scene;
    bool sceneChanges = false;
    for (size_t i = 0; i < picks.size(); ++i) {
        const auto& pick = picks[i];
        if (pick.key == "RTCHE_RESOLUCAO") scene = Plain(AdviceWord(pick));
        if (pick.key == "RTCHE_QUALIDADE") scene += L" " + Plain(AdviceWord(pick));
        if (pick.value == now[i].value) continue;
        set.push_back(pick);
        before.push_back(now[i]);
        const auto name = names.find(pick.key);
        if (name != names.end()) list += L"\n• " + name->second + L": " + AdviceWord(now[i]) + L" → " + AdviceWord(pick);
        else sceneChanges = true; // the size and the part of it: one line for both
    }
    if (sceneChanges) list = L"\n• Renderização: " + Scene(window) + L" → " + scene + list;

    const auto gb = [](unsigned long long mb) { return std::to_wstring((mb + 512) / 1024) + L" GB"; };
    const std::wstring facts = L"ESTE PC\nPlaca: " + pc.card + L" (" + gb(pc.cardMB) + L")\nProcessador: " + pc.processor + L" (" +
                               std::to_wstring(pc.threads) + L" threads)\nMemória: " + gb(pc.ramMB) + L"\nTela: " + std::to_wstring(pc.width) +
                               L" × " + std::to_wstring(pc.height) + L", " + std::to_wstring(pc.hz) + L" Hz";
    if (set.empty()) {
        std::vector<recomendado::Pick> old;
        for (const auto& line : LinesOf(BeforeAdvice())) {
            const auto equals = line.find('=');
            if (line.size() < 3 || line[1] != ' ' || equals == std::string::npos) continue;
            // ("F": written by an earlier launcher in F10's own file, a line here now.)
            const auto value = line.substr(equals + 1);
            if (line[0] == 'F') old.push_back({sincronia::Line + line.substr(2, equals - 2), value == "default" ? std::string() : value});
            else old.push_back({line.substr(2, equals - 2), value});
            // Kept by 1.33.2 or before: one line for what are two lists now.
            if (old.back().key == "RTCHE_FSR") {
                old.push_back({"RTCHE_RESOLUCAO", ""});
                old.push_back({"RTCHE_QUALIDADE", ""});
            }
        }
        if (old.empty()) {
            AskAdvice(window, facts + L"\n\nJá está tudo no recomendado para este PC.", MB_OK | MB_ICONINFORMATION);
            SetStatus(window, L"Já está tudo no recomendado para este PC.", {});
        } else if (AskAdvice(window, facts + L"\n\nJá está tudo no recomendado para este PC.\n\nQuer voltar para a configuração que você tinha antes?",
                             MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION) == IDYES) {
            SetPicks(old);
            std::error_code error;
            std::filesystem::remove(BeforeAdvice(), error);
            FillSettings(window);
            InvalidateRect(window, nullptr, FALSE);
            SetStatus(window, L"Voltou a configuração que você tinha antes.", {});
        }
        return;
    }
    std::wstring text = facts + L"\n\nO RECOMENDADO MUDA" + list +
                        L"\n\nA ideia é chegar perto de 30 FPS sem contar a geração de quadros. Depois você pode trocar qualquer opção, aqui ou no F10.";
    if (tier <= recomendado::Tier::Entry) text += L"\n\nNesta placa, cenas pesadas ainda podem ficar abaixo de 30 FPS.";
    if (AskAdvice(window, text + L"\n\nAplicar agora?", MB_YESNO | MB_ICONQUESTION) != IDYES) {
        SetStatus(window, L"Nada foi mudado.", {});
        return;
    }
    std::vector<std::string> kept;
    for (const auto& pick : before) kept.push_back("P " + pick.key + "=" + pick.value);
    WriteLines(BeforeAdvice(), kept, "\r\n");
    SetPicks(set);
    FillSettings(window);
    InvalidateRect(window, nullptr, FALSE);
    SetStatus(window, L"Configurado para este PC. Clique de novo no botão se quiser voltar ao que era.", {});
}

// Whether the launcher has no choice kept yet: its first opening on this PC.
bool NothingChosenYet()
{
    const auto lines = LinesOf(ProfileFolder() / L"scarlett-pc-settings.txt");
    return std::none_of(lines.begin(), lines.end(), [](const std::string& line) { return line.find('=') != std::string::npos; });
}

// ---------------------------------------------------------------------------
// Buttons, all drawn here. What lies under one ([`Under`]) is kept in its
// user data, so that its round corners blend in.

enum class Kind { Primary, Secondary, Tab, Side, Link };

Kind KindOf(int id)
{
    if (id == PlayButton || id == StarYesButton) return Kind::Primary;
    if (id >= TabFirst && id < TabFirst + TabCount) return Kind::Tab;
    if (id >= SideFirst && id < SideFirst + SideCount) return Kind::Side;
    if (id >= LinkProfiles && id <= LinkFolder) return Kind::Link;
    return Kind::Secondary;
}

COLORREF Under(HWND control)
{
    const auto value = GetWindowLongPtrW(control, GWLP_USERDATA);
    return value ? static_cast<COLORREF>(value - 1) : Background;
}

void SetUnder(HWND control, COLORREF colour)
{
    SetWindowLongPtrW(control, GWLP_USERDATA, static_cast<LONG_PTR>(colour) + 1);
}

// The request for a star on GitHub, in the launcher's look. "Dar estrela"
// opens the project's page; it and "Já dei" are remembered (estrela.txt in
// the profile folder) and the request does not come back; "Agora não" asks
// again at the next start.
int starChoice = 0;
bool starDone = false;

LRESULT CALLBACK StarProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
{
    switch (message) {
    case WM_COMMAND: {
        const int id = LOWORD(wParam);
        if (id == StarYesButton || id == IDOK || id == IDCANCEL) {
            starChoice = id;
            starDone = true;
            return 0;
        }
        break;
    }
    case WM_CLOSE:
        starChoice = IDCANCEL;
        starDone = true;
        return 0;
    case WM_ERASEBKGND:
        return 1;
    case WM_PAINT: {
        PAINTSTRUCT paint{};
        HDC dc = BeginPaint(window, &paint);
        RECT client{};
        GetClientRect(window, &client);
        const float w = static_cast<float>(client.right), h = static_cast<float>(client.bottom);
        Gdiplus::Bitmap buffer(client.right, client.bottom);
        Gdiplus::Graphics g(&buffer);
        g.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        Fill(g, Background, 0, 0, w, h);
        Fill(g, BarBack, 0, 0, w, 62);
        Fill(g, LineColour, 0, 61, w, 1);
        g.SetTextRenderingHint(Gdiplus::TextRenderingHintAntiAliasGridFit);
        DrawBrandText(g, L"ROCKSTCHE", 24, 12, 26.0f, 1.5f);
        g.SetTextRenderingHint(Gdiplus::TextRenderingHintClearTypeGridFit);
        Accent(g, 24, 88, 4, 26);
        Txt(g, L"GOSTOU DO ROCKSTCHE?", Gdiplus::RectF(38, 86, w - 62, 28), 17.0f, 2, Orange);
        Txt(g, L"Dê uma estrela ao projeto no GitHub. É de graça, leva um clique e ajuda o ROCKSTCHE "
               L"a crescer e a chegar a mais gente.",
            Gdiplus::RectF(38, 124, w - 62, 64), 13.5f, 0, Grey, Gdiplus::StringAlignmentNear,
            Gdiplus::StringAlignmentNear, true);
        if (githubStars >= 0) {
            Txt(g, StarsText(githubStars) + L" até agora", Gdiplus::RectF(38, 192, w - 62, 22), 13.5f, 1, Amber);
        }
        Gdiplus::Graphics screen(dc);
        screen.DrawImage(&buffer, 0, 0);
        EndPaint(window, &paint);
        return 0;
    }
    case WM_DRAWITEM: {
        const auto& item = *reinterpret_cast<DRAWITEMSTRUCT*>(lParam);
        if (item.CtlType != ODT_BUTTON) break;
        DrawButton(item);
        return TRUE;
    }
    case WM_SETCURSOR:
        if (reinterpret_cast<HWND>(wParam) != window) {
            SetCursor(LoadCursorW(nullptr, IDC_HAND));
            return TRUE;
        }
        break;
    }
    return DefWindowProcW(window, message, wParam, lParam);
}

void ShowStarAsk(HWND owner)
{
    const auto mark = ProfileFolder() / L"estrela.txt";
    std::error_code error;
    if (std::filesystem::exists(mark, error)) return;
    static bool registered = false;
    if (!registered) {
        WNDCLASSW star{};
        star.hInstance = GetModuleHandleW(nullptr);
        star.lpfnWndProc = StarProc;
        star.lpszClassName = L"RockstcheStarWindow";
        star.hCursor = LoadCursorW(nullptr, IDC_ARROW);
        registered = RegisterClassW(&star) != 0;
    }
    RECT frame{0, 0, 540, 300};
    AdjustWindowRectEx(&frame, WS_POPUP | WS_CAPTION | WS_SYSMENU, FALSE, WS_EX_DLGMODALFRAME);
    const int width = frame.right - frame.left, height = frame.bottom - frame.top;
    RECT box{};
    GetWindowRect(owner, &box);
    HWND window = CreateWindowExW(WS_EX_DLGMODALFRAME, L"RockstcheStarWindow", L"ROCKSTCHE",
        WS_POPUP | WS_CAPTION | WS_SYSMENU,
        (box.left + box.right - width) / 2, (box.top + box.bottom - height) / 2, width, height,
        owner, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (!window) return;
    const BOOL dark = TRUE;
    DwmSetWindowAttribute(window, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
    const COLORREF caption = BarBack;
    DwmSetWindowAttribute(window, 35 /* DWMWA_CAPTION_COLOR */, &caption, sizeof caption);
    SetUnder(AddControl(window, L"BUTTON", L"★  Dar estrela", WS_TABSTOP | BS_OWNERDRAW, 24, 232, 220, 46, StarYesButton), Background);
    SetUnder(AddControl(window, L"BUTTON", L"Já dei", WS_TABSTOP | BS_OWNERDRAW, 258, 234, 120, 42, IDOK), Background);
    SetUnder(AddControl(window, L"BUTTON", L"Agora não", WS_TABSTOP | BS_OWNERDRAW, 392, 234, 124, 42, IDCANCEL), Background);
    starDone = false;
    starChoice = 0;
    EnableWindow(owner, FALSE);
    ShowWindow(window, SW_SHOW);
    MSG message{};
    while (!starDone && GetMessageW(&message, nullptr, 0, 0) > 0) {
        if (!IsDialogMessageW(window, &message)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    EnableWindow(owner, TRUE);
    DestroyWindow(window);
    SetForegroundWindow(owner);
    if (message.message == WM_QUIT) PostQuitMessage(static_cast<int>(message.wParam));
    if (starChoice == StarYesButton) {
        ShellExecuteW(owner, L"open", RepoUrl, nullptr, nullptr, SW_SHOWNORMAL);
    }
    if (starChoice == StarYesButton || starChoice == IDOK) {
        std::filesystem::create_directories(ProfileFolder(), error);
        std::ofstream(mark, std::ios::binary) << "1\n";
    }
}

void DrawButton(const DRAWITEMSTRUCT& item)
{
    const int id = static_cast<int>(item.CtlID);
    const Kind kind = KindOf(id);
    const bool disabled = (item.itemState & ODS_DISABLED) != 0;
    const bool pressed = (item.itemState & ODS_SELECTED) != 0;
    const bool hover = !disabled && !pressed && hoveredButton == id;
    const bool active = (kind == Kind::Tab && id - TabFirst == currentPage) ||
                        (kind == Kind::Side && id - SideFirst == currentSection);
    const int width = item.rcItem.right - item.rcItem.left;
    const int height = item.rcItem.bottom - item.rcItem.top;
    wchar_t label[128]{};
    GetWindowTextW(item.hwndItem, label, ARRAYSIZE(label));
    HDC dc = CreateCompatibleDC(item.hDC);
    HBITMAP bitmap = CreateCompatibleBitmap(item.hDC, width, height);
    const auto previous = SelectObject(dc, bitmap);
    { RECT all{0, 0, width, height}; HBRUSH b = CreateSolidBrush(Under(item.hwndItem)); FillRect(dc, &all, b); DeleteObject(b); }
    {
        Gdiplus::Graphics canvas(dc);
        canvas.SetSmoothingMode(Gdiplus::SmoothingModeAntiAlias);
        canvas.SetPixelOffsetMode(Gdiplus::PixelOffsetModeHalf);
        canvas.SetTextRenderingHint(Gdiplus::TextRenderingHintClearTypeGridFit);
        const float fw = static_cast<float>(width), fh = static_cast<float>(height);
        const COLORREF under = Under(item.hwndItem);
        Fill(canvas, under, 0, 0, fw, fh);
        const Gdiplus::RectF box(0, 0, fw, fh);
        switch (kind) {
        case Kind::Tab: {
            if (active) Fill(canvas, RGB(14, 21, 28), 0, 0, fw, fh);
            Txt(canvas, label, box, 14.0f, 1, active || hover ? Foreground : Grey,
                Gdiplus::StringAlignmentCenter, Gdiplus::StringAlignmentCenter);
            if (active) {
                Gdiplus::LinearGradientBrush bar(Gdiplus::PointF(0, 0), Gdiplus::PointF(fw, 0), Gc(RGB(237, 28, 36)), Gc(Amber));
                SetBrandColours(bar);
                canvas.FillRectangle(&bar, 0.0f, fh - 3, fw, 3.0f);
            }
            break;
        }
        case Kind::Side: {
            if (active || hover) Fill(canvas, active ? RGB(21, 31, 41) : RGB(17, 26, 34), 0, 0, fw, fh);
            if (active) Accent(canvas, 0, 0, 3, fh);
            Txt(canvas, label, Gdiplus::RectF(24, 0, fw - 70, fh), 15.0f, active ? 1 : 0, active || hover ? Foreground : Grey,
                Gdiplus::StringAlignmentNear, Gdiplus::StringAlignmentCenter);
            if (Sections[id - SideFirst].fresh) NewMark(canvas, fw - 100, fh / 2 - 8);
            Txt(canvas, std::to_wstring(RowsOf(id - SideFirst)), Gdiplus::RectF(fw - 50, 0, 26, fh), 12.5f, 1,
                active ? Orange : Dim, Gdiplus::StringAlignmentFar, Gdiplus::StringAlignmentCenter);
            break;
        }
        case Kind::Link:
            Txt(canvas, label, box, 13.0f, 1, disabled ? Dim : hover ? Foreground : Orange,
                Gdiplus::StringAlignmentFar, Gdiplus::StringAlignmentCenter);
            break;
        case Kind::Primary:
        case Kind::Secondary: {
            const float x = 1.5f, y = 1.5f, w = fw - 3, h = fh - 3;
            if (id == AdviseHomeButton && banner && banner->GetLastStatus() == Gdiplus::Ok) {
                // Its corners show the picture it lies on.
                canvas.DrawImage(banner.get(), Gdiplus::Rect(-AdviseHomeX, -AdviseHomeY, ClientW, BannerH));
            }
            Gdiplus::GraphicsPath shape;
            RoundedRect(shape, x, y, w, h, kind == Kind::Primary ? 16.0f : 14.0f);
            const Gdiplus::Color white(255, 255, 255), black(0, 0, 0);
            // An update waiting is filled as the big button; none, a quiet green rim.
            const bool waiting = id == UpdateButton && updateState == UpdateState::Available;
            const bool current = id == UpdateButton && updateState == UpdateState::Current;
            if (disabled) {
                Gdiplus::SolidBrush grey(Gc(RGB(38, 50, 60)));
                canvas.FillPath(&grey, &shape);
            } else if (kind == Kind::Primary || waiting) {
                const float light = hover ? 0.18f : 0.0f, dark = pressed ? 0.22f : 0.0f;
                const Gdiplus::Color colours[] = {
                    Mix(Mix(Gdiplus::Color(237, 28, 36), white, light), black, dark),
                    Mix(Mix(Gdiplus::Color(255, 106, 61), white, light), black, dark),
                    Mix(Mix(Gdiplus::Color(255, 179, 71), white, light), black, dark)};
                const Gdiplus::REAL places[] = {0.0f, 0.5f, 1.0f};
                Gdiplus::LinearGradientBrush fill(Gdiplus::PointF(x, 0), Gdiplus::PointF(x + w, 0), colours[0], colours[2]);
                fill.SetInterpolationColors(colours, places, 3);
                canvas.FillPath(&fill, &shape);
                Gdiplus::GraphicsPath gloss;
                RoundedRect(gloss, x + 2, y + 2, w - 4, h / 2 - 1, 12.0f);
                Gdiplus::LinearGradientBrush shine(Gdiplus::PointF(0, y), Gdiplus::PointF(0, y + h / 2 + 2),
                    Gdiplus::Color(pressed ? 20 : 70, 255, 255, 255), Gdiplus::Color(0, 255, 255, 255));
                shine.SetWrapMode(Gdiplus::WrapModeTileFlipXY);
                canvas.FillPath(&shine, &gloss);
            } else {
                const Gdiplus::Color top = pressed ? Gdiplus::Color(14, 20, 28) : hover ? Gdiplus::Color(44, 58, 74) : Gdiplus::Color(28, 39, 52);
                const Gdiplus::Color bottom = pressed ? Gdiplus::Color(20, 28, 38) : hover ? Gdiplus::Color(28, 38, 50) : Gdiplus::Color(18, 26, 35);
                Gdiplus::LinearGradientBrush fill(Gdiplus::PointF(0, y), Gdiplus::PointF(0, y + h), top, bottom);
                canvas.FillPath(&fill, &shape);
                Gdiplus::LinearGradientBrush rim(Gdiplus::PointF(x, 0), Gdiplus::PointF(x + w, 0), Gdiplus::Color(237, 28, 36), Gdiplus::Color(255, 179, 71));
                SetBrandColours(rim);
                Gdiplus::Pen edge(&rim, hover ? 2.0f : 1.3f);
                Gdiplus::Pen calm(Gdiplus::Color(72, 168, 110), hover ? 2.0f : 1.3f);
                canvas.DrawPath(current ? &calm : &edge, &shape);
            }
            if ((item.itemState & ODS_FOCUS) && !(item.itemState & ODS_NOFOCUSRECT)) {
                Gdiplus::GraphicsPath inner;
                RoundedRect(inner, x + 3, y + 3, w - 6, h - 6, 12.0f);
                Gdiplus::Pen focus(Gdiplus::Color(110, 255, 255, 255), 1.0f);
                focus.SetDashStyle(Gdiplus::DashStyleDot);
                canvas.DrawPath(&focus, &inner);
            }
            Gdiplus::RectF text(0, pressed ? 1.0f : 0.0f, fw, fh);
            Txt(canvas, label, text, kind == Kind::Primary ? 19.0f : 14.5f, kind == Kind::Primary ? 2 : 1,
                disabled ? RGB(110, 128, 140) : kind == Kind::Primary || waiting || hover ? RGB(255, 255, 255) : Foreground,
                Gdiplus::StringAlignmentCenter, Gdiplus::StringAlignmentCenter);
            break;
        }
        }
    }
    BitBlt(item.hDC, item.rcItem.left, item.rcItem.top, width, height, dc, 0, 0, SRCCOPY);
    SelectObject(dc, previous);
    DeleteObject(bitmap);
    DeleteDC(dc);
}

bool IsButton(int id)
{
    return id == PlayButton || id == PreloadButton || id == ImportSaveButton || id == BrowseButton ||
           id == NewProfileButton || id == LogsButton || id == SavesFolderButton || id == ErrorLogsButton || id == UpdateButton || id == VerifyButton || id == AdviseButton || id == AdviseHomeButton ||
           id == ScanButton || id == FetchAllButton || (id >= PartFirst && id < PartFirst + PartCount) ||
           (id >= TabFirst && id < TabFirst + TabCount) || (id >= SideFirst && id < SideFirst + SideCount) ||
           (id >= LinkProfiles && id <= LinkFolder);
}

// The lists of the section shown, each at its row; those scrolled out are hidden.
void PlaceRows(HWND window)
{
    const HWND focus = GetFocus();
    HDWP moves = BeginDeferWindowPos(SettingCount);
    for (int i = 0; i < SettingCount; ++i) {
        const int row = SettingRow(i) - sectionAt[Settings[i].section];
        const bool seen = currentPage == 1 && Settings[i].section == currentSection && row >= 0 && row < RowsShown;
        HWND list = GetDlgItem(window, GraphicsFirst + i);
        if (!seen && !(GetWindowLongPtrW(list, GWL_STYLE) & WS_VISIBLE)) continue;
        if (!seen && list == focus) SetFocus(window);
        if (moves) {
            moves = DeferWindowPos(moves, list, nullptr, ListX, RowsTop + (std::clamp)(row, 0, RowsShown - 1) * RowH + 22, 0, 0,
                                   SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOCOPYBITS | (seen ? SWP_SHOWWINDOW : SWP_HIDEWINDOW));
        }
    }
    if (moves) EndDeferWindowPos(moves);
}

// Scrolls the page shown so that row `at` comes first.
void ScrollTo(HWND window, int at)
{
    const auto rows = Scrolled();
    if (!rows.at) return;
    at = (std::clamp)(at, 0, (std::max)(0, rows.count - rows.shown));
    if (at == *rows.at) return;
    *rows.at = at;
    if (currentPage == 1) PlaceRows(window);
    else PlaceParts(window);
    const RECT page{currentPage == 1 ? SideW : 0, TopH, ClientW, BottomY};
    InvalidateRect(window, &page, FALSE);
    UpdateWindow(window);
}

// Whether one of the lists is open: the wheel and the keys are then its own.
bool ListOpen(HWND window)
{
    for (int id : {SaveProfileCombo, ProfilesCombo, ShaderDiskCombo}) {
        if (SendDlgItemMessageW(window, id, CB_GETDROPPEDSTATE, 0, 0)) return true;
    }
    for (int i = 0; i < SettingCount; ++i) {
        if (Settings[i].section == currentSection && SendDlgItemMessageW(window, GraphicsFirst + i, CB_GETDROPPEDSTATE, 0, 0)) return true;
    }
    return false;
}

// Shows the controls of `page` (and of the settings' `section`), hides the rest.
void GoTo(HWND window, int page, int section)
{
    currentPage = page;
    if (section >= 0) currentSection = section;
    // All at once: shown one by one, each button was seen white before it painted itself.
    const bool seen = IsWindowVisible(window) != FALSE;
    if (seen) SendMessageW(window, WM_SETREDRAW, FALSE, 0);
    auto show = [&](int id, bool on) { ShowWindow(GetDlgItem(window, id), on ? SW_SHOW : SW_HIDE); };
    for (int id : {SaveProfileCombo, LinkProfiles, LinkSettings, LinkShaders, LinkFolder}) show(id, page == 0);
    for (int i = 0; i < SideCount; ++i) show(SideFirst + i, page == 1);
    show(AdviseButton, page == 1);
    show(AdviseHomeButton, page == 0);
    PlaceRows(window);
    for (int id : {PathField, BrowseButton, PreloadButton, LogsButton, VerifyButton, ShaderDiskCombo}) show(id, page == 1 && currentSection == FolderSection);
    for (int id : {ProfilesCombo, NewProfileButton, ImportSaveButton, SavesFolderButton}) show(id, page == 2);
    for (int id : {ScanButton, FetchAllButton}) show(id, page == 3);
    if (page == 3) ShowParts(window);
    else PlaceParts(window);
    for (int i = 0; i < TabCount; ++i) InvalidateRect(GetDlgItem(window, TabFirst + i), nullptr, FALSE);
    for (int i = 0; i < SideCount; ++i) InvalidateRect(GetDlgItem(window, SideFirst + i), nullptr, FALSE);
    if (seen) {
        SendMessageW(window, WM_SETREDRAW, TRUE, 0);
        RedrawWindow(window, nullptr, nullptr, RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW);
    } else {
        InvalidateRect(window, nullptr, FALSE);
    }
}

void OpenFolder(const std::filesystem::path& folder)
{
    std::error_code error;
    std::filesystem::create_directories(folder, error);
    ShellExecuteW(nullptr, L"open", folder.c_str(), nullptr, nullptr, SW_SHOWNORMAL);
}

// The name of the graphics card Windows shows on.
std::wstring GraphicsCardName()
{
    DISPLAY_DEVICEW device{sizeof(device)};
    for (DWORD i = 0; EnumDisplayDevicesW(nullptr, i, &device, 0); ++i) {
        if (device.StateFlags & DISPLAY_DEVICE_PRIMARY_DEVICE) {
            std::wstring name = device.DeviceString;
            for (const wchar_t* prefix : {L"AMD Radeon ", L"NVIDIA GeForce ", L"Intel(R) "}) {
                if (name.rfind(prefix, 0) == 0) {
                    const std::wstring brand = name.substr(0, name.find(L' '));
                    return brand + L" · " + name.substr(wcslen(prefix));
                }
            }
            return name;
        }
        device = DISPLAY_DEVICEW{sizeof(device)};
    }
    return {};
}

void DarkControl(HWND control)
{
    SetWindowTheme(control, L"DarkMode_CFD", nullptr);
}

void DefaultStatus()
{
    std::wstring profile;
    try { profile = ActiveProfile(); } catch (const std::exception&) {}
    statusText = L"Perfil de save: " + profile + L".  F10 no jogo abre as configurações, F3 mostra os FPS.";
    statusTitle.clear();
}

// The disks listed in the shaders' list, after "Padrão" (index 0).
std::vector<Disk> shaderDisks;

// Fills the shaders' disk list and selects the saved disk.
void FillShaderDisks(HWND window)
{
    HWND combo = GetDlgItem(window, ShaderDiskCombo);
    SendMessageW(combo, CB_RESETCONTENT, 0, 0);
    std::wstring system = L"C";
    try { system = ProfileFolder().wstring().substr(0, 1); } catch (const std::exception&) {}
    SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>((L"Padrão (" + system + L":, pasta do usuário)").c_str()));
    shaderDisks = OtherDisks();
    std::string saved;
    try { saved = ProfileValue(ShaderDiskKey); } catch (const std::exception&) {}
    int selected = 0;
    for (size_t i = 0; i < shaderDisks.size(); ++i) {
        const auto& disk = shaderDisks[i];
        const std::wstring text = std::wstring(1, disk.letter) + L":  ·  " + std::to_wstring(disk.freeGB) + L" GB livres";
        SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(text.c_str()));
        if (!saved.empty() && towupper(static_cast<wchar_t>(saved[0])) == disk.letter) selected = static_cast<int>(i) + 1;
    }
    if (!saved.empty() && selected == 0) {
        // Chosen before and not here now (a disk taken out): said so in the list.
        const std::wstring text = std::wstring(1, static_cast<wchar_t>(saved[0])) + L":  ·  não encontrado";
        SendMessageW(combo, CB_ADDSTRING, 0, reinterpret_cast<LPARAM>(text.c_str()));
        shaderDisks.push_back({static_cast<wchar_t>(towupper(static_cast<wchar_t>(saved[0]))), 0});
        selected = static_cast<int>(shaderDisks.size());
    }
    SendMessageW(combo, CB_SETCURSEL, selected, 0);
}

// The shaders' disk chosen in the list: the made shaders are moved there
// (if the player wants), then the profile says where they are.
void ChangeShaderDisk(HWND window)
{
    HWND combo = GetDlgItem(window, ShaderDiskCombo);
    const auto selected = SendMessageW(combo, CB_GETCURSEL, 0, 0);
    const std::string to = selected > 0 && static_cast<size_t>(selected) <= shaderDisks.size()
        ? std::string(1, static_cast<char>(shaderDisks[selected - 1].letter)) : std::string{};
    const std::string from = ProfileValue(ShaderDiskKey);
    if (to == from) return;
    if (VictoryIsRunning()) {
        MessageBoxW(window, L"Feche o jogo (ou o pré-carregamento) antes de trocar o disco dos shaders.", L"ROCKSTCHE", MB_OK | MB_ICONINFORMATION);
        FillShaderDisks(window);
        return;
    }
    const auto source = ShaderFolder(from);
    const auto target = ShaderFolder(to);
    std::error_code error;
    std::filesystem::create_directories(target, error);
    if (!std::filesystem::is_directory(target, error)) {
        MessageBoxW(window, (L"Não consegui criar a pasta " + target.wstring() + L". Escolha outro disco.").c_str(), L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
        FillShaderDisks(window);
        return;
    }
    const bool made = std::filesystem::is_directory(source, error) && !std::filesystem::is_empty(source, error);
    if (made) {
        const std::wstring ask = L"Mover os shaders já prontos para " + target.wstring() + L"?\n\n"
            L"Sim: move tudo (pode levar alguns minutos; não precisa compilar de novo).\n"
            L"Não: começa do zero no disco novo (a primeira partida compila os shaders de novo).";
        const int answer = MessageBoxW(window, ask.c_str(), L"ROCKSTCHE - disco dos shaders", MB_YESNOCANCEL | MB_ICONQUESTION);
        if (answer == IDCANCEL) {
            FillShaderDisks(window);
            return;
        }
        if (answer == IDYES) {
            // Room for them on the new disk first (with 1 GB to spare).
            SetCursor(LoadCursorW(nullptr, IDC_WAIT));
            SetStatus(window, L"Calculando o tamanho dos shaders...");
            UpdateWindow(window);
            unsigned long long size = 0;
            for (auto it = std::filesystem::recursive_directory_iterator(source, error);
                 it != std::filesystem::recursive_directory_iterator(); it.increment(error)) {
                if (!error && it->is_regular_file(error)) size += it->file_size(error);
            }
            ULARGE_INTEGER free{};
            if (GetDiskFreeSpaceExW(target.root_path().c_str(), &free, nullptr, nullptr) && free.QuadPart < size + (1ull << 30)) {
                const std::wstring full = L"Os shaders ocupam " + std::to_wstring(size >> 30) + L" GB e o disco " +
                    target.root_name().wstring() + L" tem só " + std::to_wstring(free.QuadPart >> 30) +
                    L" GB livres. Libere espaço ou escolha outro disco.";
                MessageBoxW(window, full.c_str(), L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
                FillShaderDisks(window);
                SetStatus(window, L"Disco dos shaders não trocado.");
                return;
            }
            // Everything in the folder, into the new one (double-null ended lists).
            std::wstring items = (source / L"*").wstring();
            items.push_back(L'\0');
            std::wstring into = target.wstring();
            into.push_back(L'\0');
            SHFILEOPSTRUCTW move{};
            move.hwnd = window;
            move.wFunc = FO_MOVE;
            move.pFrom = items.c_str();
            move.pTo = into.c_str();
            move.fFlags = FOF_NOCONFIRMATION | FOF_NOCONFIRMMKDIR | FOF_NOERRORUI;
            move.lpszProgressTitle = L"ROCKSTCHE - movendo os shaders";
            SetStatus(window, L"Movendo os shaders para " + target.wstring() + L"...");
            const int result = SHFileOperationW(&move);
            if (result != 0 || move.fAnyOperationsAborted) {
                MessageBoxW(window, L"Os shaders não foram movidos inteiros. O disco continua o de antes; tente de novo.",
                            L"ROCKSTCHE", MB_OK | MB_ICONWARNING);
                FillShaderDisks(window);
                SetStatus(window, L"Disco dos shaders não trocado.");
                return;
            }
            std::filesystem::remove(source, error); // only if it was left empty
        }
    }
    SetProfileValue(ShaderDiskKey, to);
    FillShaderDisks(window);
    SetStatus(window, L"Disco dos shaders: " + target.wstring() + L". Vale ao abrir o jogo.");
}

// Page Up and Page Down, from the message loop (wParam: -1 or 1).
constexpr UINT ScrollKey = WM_APP + 27;
// Where on the scroll bar's thumb the mouse holds it; -1: it does not.
float trackHeld = -1;

LRESULT CALLBACK WindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
{
    switch (message) {
    case WM_CREATE: {
        // Tabs.
        const wchar_t* tabs[TabCount] = {L"JOGAR", L"CONFIGURAÇÕES", L"PERFIS", L"COMPONENTES"};
        for (int i = 0; i < TabCount; ++i) {
            SetUnder(AddControl(window, L"BUTTON", tabs[i], BS_OWNERDRAW, 292 + i * 146, 0, 146, TopH - 1, TabFirst + i), BarBack);
        }
        // Jogar: the cards' controls.
        const int strip = TopH + BannerH, column = ClientW / 4;
        HWND combo = AddControl(window, L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL,
                                24, strip + 52, column - 48, 300, SaveProfileCombo);
        DarkControl(combo);
        SendMessageW(combo, CB_SETITEMHEIGHT, static_cast<WPARAM>(-1), 24);
        const wchar_t* links[] = {L"Gerenciar ›", L"Configurar ›", L"Pré-carregar ›", L"Alterar ›"};
        for (int k = 0; k < 4; ++k) {
            SetUnder(AddControl(window, L"BUTTON", links[k], BS_OWNERDRAW, column * (k + 1) - 140, strip + 14, 116, 24, LinkProfiles + k), StripBack);
        }
        SetUnder(AddControl(window, L"BUTTON", L"Configurar para este PC", WS_TABSTOP | BS_OWNERDRAW,
                            AdviseHomeX, TopH + AdviseHomeY, AdviseHomeW, 44, AdviseHomeButton), RGB(30, 22, 48));
        // Configurações: the sections and their settings.
        for (int i = 0; i < SideCount; ++i) {
            SetUnder(AddControl(window, L"BUTTON", Sections[i].name, BS_OWNERDRAW, 0, TopH + 50 + i * 40, SideW - 1, 39, SideFirst + i), SideBack);
        }
        SetUnder(AddControl(window, L"BUTTON", L"Configurar para este PC", WS_TABSTOP | BS_OWNERDRAW,
                            16, TopH + 50 + SideCount * 40 + 14, SideW - 33, 42, AdviseButton), SideBack);
        constexpr int controlX = ListX;
        for (int i = 0; i < SettingCount; ++i) {
            HWND list = AddControl(window, L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL,
                                   controlX, RowsTop + 22, ListW, 320, GraphicsFirst + i);
            DarkControl(list);
            SendMessageW(list, CB_SETITEMHEIGHT, static_cast<WPARAM>(-1), 24);
        }
        FillSettings(window);
        std::filesystem::path folder;
        try { folder = LoadGameFolder(); } catch (const std::exception&) {}
        HWND path = AddControl(window, L"EDIT", folder.c_str(), WS_TABSTOP | ES_AUTOHSCROLL | ES_READONLY | WS_BORDER,
                               controlX - 200, TopH + 62 + 24, 360, 30, PathField);
        DarkControl(path);
        SetUnder(AddControl(window, L"BUTTON", L"Escolher pasta", WS_TABSTOP | BS_OWNERDRAW,
                            controlX + 170, TopH + 62 + 21, 160, 38, BrowseButton), Background);
        SetUnder(AddControl(window, L"BUTTON", L"Pré-carregar shaders", WS_TABSTOP | BS_OWNERDRAW,
                            controlX, TopH + 62 + 76 + 19, 330, 40, PreloadButton), Background);
        SetUnder(AddControl(window, L"BUTTON", L"Abrir pasta de logs", WS_TABSTOP | BS_OWNERDRAW,
                            controlX, TopH + 62 + 152 + 19, 330, 40, LogsButton), Background);
        SetUnder(AddControl(window, L"BUTTON", L"Verificar e corrigir", WS_TABSTOP | BS_OWNERDRAW,
                            controlX, TopH + 62 + 228 + 19, 330, 40, VerifyButton), Background);
        HWND disks = AddControl(window, L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL,
                                controlX, TopH + 62 + 304 + 22, 330, 300, ShaderDiskCombo);
        DarkControl(disks);
        SendMessageW(disks, CB_SETITEMHEIGHT, static_cast<WPARAM>(-1), 24);
        try { FillShaderDisks(window); } catch (const std::exception&) {}
        // Perfis.
        HWND profiles = AddControl(window, L"COMBOBOX", L"", WS_TABSTOP | CBS_DROPDOWNLIST | WS_VSCROLL,
                                   40, TopH + 160, 360, 300, ProfilesCombo);
        DarkControl(profiles);
        SendMessageW(profiles, CB_SETITEMHEIGHT, static_cast<WPARAM>(-1), 24);
        SetUnder(AddControl(window, L"BUTTON", L"Novo perfil", WS_TABSTOP | BS_OWNERDRAW, 40, TopH + 214, 175, 42, NewProfileButton), Background);
        SetUnder(AddControl(window, L"BUTTON", L"Importar save", WS_TABSTOP | BS_OWNERDRAW, 225, TopH + 214, 175, 42, ImportSaveButton), Background);
        SetUnder(AddControl(window, L"BUTTON", L"Abrir pasta dos saves", WS_TABSTOP | BS_OWNERDRAW, 40, TopH + 266, 360, 42, SavesFolderButton), Background);
        // Always: the big button.
        SetUnder(AddControl(window, L"BUTTON", L"Escanear de novo", WS_TABSTOP | BS_OWNERDRAW, ClientW - 40 - 400, TopH + 12, 180, 38, ScanButton), Background);
        SetUnder(AddControl(window, L"BUTTON", L"Baixar tudo que falta", WS_TABSTOP | BS_OWNERDRAW, ClientW - 40 - 210, TopH + 12, 210, 38, FetchAllButton), Background);
        for (int i = 0; i < PartCount; ++i) {
            SetUnder(AddControl(window, L"BUTTON", L"", WS_TABSTOP | BS_OWNERDRAW, ClientW - 40 - 150, RowsTop + 8, 134, 37, PartFirst + i), CardBack);
        }
        SetUnder(AddControl(window, L"BUTTON", L"ABRIR JOGO", WS_TABSTOP | BS_OWNERDRAW,
                            ClientW - 330, BottomY + 16, 306, 58, PlayButton), BarBack);
        // Always too: the logs' folder, for whoever is asked for them.
        SetUnder(AddControl(window, L"BUTTON", L"Logs de erros", WS_TABSTOP | BS_OWNERDRAW,
                            ClientW - 330 - 368, BottomY + 23, 140, 44, ErrorLogsButton), BarBack);
        // Between them: whether there is an update, taken only by a click.
        SetUnder(AddControl(window, L"BUTTON", L"", WS_TABSTOP | BS_OWNERDRAW,
                            ClientW - 330 - 218, BottomY + 23, 204, 44, UpdateButton), BarBack);
        try { FillProfiles(window); } catch (const std::exception&) {}
        gpuName = GraphicsCardName();
        DefaultStatus();
        GoTo(window, 0);
        SetTimer(window, HoverTimer, 40, nullptr);
        {
            std::ifstream file(LauncherFolder() / L"versao.txt", std::ios::binary);
            std::string line;
            std::getline(file, line);
            while (!line.empty() && (line.back() == '\r' || line.back() == ' ')) line.pop_back();
            appVersion.assign(line.begin(), line.end());
        }
        PostMessageW(window, ShowUpdateNotice, 0, 0);
        StartUpdateCheck(window);
        if (HANDLE diagnosis = CreateThread(nullptr, 0, DiagnoseAtStart, window, 0, nullptr)) CloseHandle(diagnosis);
        return 0;
    }
    case ShowUpdateNotice: {
        // The update's script could not put every file in place (a file in use, an
        // antivirus): old and new files mixed do not start. Said, and put right.
        {
            std::error_code error;
            const auto mark = LauncherFolder() / L"atualizacao-falhou.txt";
            if (std::filesystem::exists(mark, error) && !VictoryIsRunning()) {
                if (MessageBoxW(window, L"A última atualização não terminou, e assim o jogo pode não abrir.\n\n"
                                        L"Baixar o pacote completo agora (cerca de 150 MB) e consertar? Saves e configurações ficam como estão.",
                                L"ROCKSTCHE - atualização", MB_YESNO | MB_ICONWARNING) == IDYES) {
                    std::filesystem::remove(mark, error);
                    partDownloading = L"Baixando o pacote do ROCKSTCHE";
                    StartRepair(window, VerifyButton, MissingFiles(nullptr));
                    return 0;
                }
            }
        }
        const bool firstOpening = NothingChosenYet();
        // What this version asks of the player (aviso-atualizacao.txt, UTF-8), shown
        // once: the profile keeps the version it was shown for.
        try {
            std::ifstream file(LauncherFolder() / L"aviso-atualizacao.txt", std::ios::binary);
            const std::string text((std::istreambuf_iterator<char>(file)), std::istreambuf_iterator<char>());
            const std::string version = Utf8(appVersion);
            if (!text.empty() && !version.empty() && ProfileValue(NoticeSeenKey) != version) {
                const int size = MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), nullptr, 0);
                std::wstring wide(static_cast<size_t>(size), L'\0');
                MultiByteToWideChar(CP_UTF8, 0, text.data(), static_cast<int>(text.size()), wide.data(), size);
                if (!wide.empty() && wide[0] == 0xFEFF) wide.erase(0, 1);
                MessageBoxW(window, wide.c_str(), (L"ROCKSTCHE " + appVersion + L": novidades").c_str(), MB_OK | MB_ICONINFORMATION);
                SetProfileValue(NoticeSeenKey, version);
            }
        } catch (const std::exception&) {}
        // A new player: the advice for their PC, offered once.
        try {
            if (firstOpening) ConfigureForThisPc(window);
        } catch (const std::exception&) {}
        return 0;
    }
    case StarsFound:
        githubStars = static_cast<int>(wParam);
        InvalidateRect(window, nullptr, FALSE);
        return 0;
    case AskStar:
        ShowStarAsk(window);
        return 0;
    case WM_MOUSEWHEEL: {
        // A notch, a row; a finer wheel's parts are added up.
        static int turned = 0;
        turned += GET_WHEEL_DELTA_WPARAM(wParam);
        const int notches = turned / WHEEL_DELTA;
        turned -= notches * WHEEL_DELTA;
        if (const auto rows = Scrolled(); notches && rows.at && !ListOpen(window)) ScrollTo(window, *rows.at - notches);
        return 0;
    }
    case ScrollKey:
        if (const auto rows = Scrolled(); rows.at) ScrollTo(window, *rows.at + static_cast<int>(wParam) * (rows.shown - 1));
        return 0;
    case WM_LBUTTONDOWN: {
        // The scroll bar: its thumb is dragged; a click beside it brings it there.
        const auto rows = Scrolled();
        const float x = static_cast<float>(GET_X_LPARAM(lParam)), y = static_cast<float>(GET_Y_LPARAM(lParam));
        if (!rows.at || rows.count <= rows.shown || x < TrackX - 8 || y < RowsTop) break;
        const auto track = TrackOf(rows);
        if (y > RowsTop + track.height) break;
        trackHeld = y >= track.y && y <= track.y + track.thumb ? y - track.y : track.thumb / 2;
        SetCapture(window);
        SendMessageW(window, WM_MOUSEMOVE, wParam, lParam);
        return 0;
    }
    case WM_MOUSEMOVE:
        if (const auto rows = Scrolled(); trackHeld >= 0 && rows.at) {
            const auto track = TrackOf(rows);
            const float part = (GET_Y_LPARAM(lParam) - trackHeld - RowsTop) / (track.height - track.thumb);
            ScrollTo(window, static_cast<int>(std::lround(part * (rows.count - rows.shown))));
            return 0;
        }
        break;
    case WM_CAPTURECHANGED:
        trackHeld = -1;
        return 0;
    case WM_LBUTTONUP:
        if (trackHeld >= 0) {
            ReleaseCapture();
            return 0;
        }
        if (githubStars >= 0 && starsBox.Contains(static_cast<float>(GET_X_LPARAM(lParam)), static_cast<float>(GET_Y_LPARAM(lParam)))) {
            ShellExecuteW(window, L"open", RepoUrl, nullptr, nullptr, SW_SHOWNORMAL);
            return 0;
        }
        break;
    case UpdateFound: {
        // Shown on the button, nothing more: the player takes it when they want.
        const std::unique_ptr<UpdateInfo> info(reinterpret_cast<UpdateInfo*>(lParam));
        updateInfo = *info;
        ShowUpdateState(window, UpdateState::Available);
        if (updateAsked) SetStatus(window, L"Versão " + updateInfo.version + L" disponível. Clique no botão para atualizar.", {});
        else PostMessageW(window, AskStar, 0, 0);
        updateAsked = false;
        return 0;
    }
    case UpdateNone:
        ShowUpdateState(window, wParam ? UpdateState::Current : UpdateState::Unknown);
        if (!updateAsked) PostMessageW(window, AskStar, 0, 0);
        else if (wParam) SetStatus(window, L"Você já tem a versão mais nova" + (appVersion.empty() ? std::wstring() : L" (" + appVersion + L")") + L".", {});
        else {
            SetStatus(window, L"Não consegui ver se há atualização. Confira a internet e tente de novo.", {});
            updateAsked = false;
            if (MessageBoxW(window, L"Não consegui falar com o GitHub para ver se há versão nova.\n\n"
                            L"Quer abrir a página de download no navegador? Lá você vê a versão mais nova e pode baixar o pacote completo.",
                            L"ROCKSTCHE - atualização", MB_YESNO | MB_ICONQUESTION) == IDYES) {
                ShellExecuteW(window, L"open", (std::wstring(RepoUrl) + L"/releases/latest").c_str(), nullptr, nullptr, SW_SHOWNORMAL);
            }
        }
        updateAsked = false;
        return 0;
    case UpdateProgress:
        if (UpdateDownloading) {
            ShowUpdateState(window, UpdateState::Downloading, static_cast<int>(wParam));
            SetStatus(window, L"Baixando a atualização... " + std::to_wstring(static_cast<int>(wParam)) + L"%", {});
        }
        return 0;
    case UpdateDownloaded:
        FinishUpdate(window, wParam != 0, std::unique_ptr<UpdateJob>(reinterpret_cast<UpdateJob*>(lParam)));
        return 0;
    case WM_SETCURSOR:
        if (IsButton(GetDlgCtrlID(reinterpret_cast<HWND>(wParam))) && IsWindowEnabled(reinterpret_cast<HWND>(wParam))) {
            SetCursor(LoadCursorW(nullptr, IDC_HAND));
            return TRUE;
        }
        if (reinterpret_cast<HWND>(wParam) == window && githubStars >= 0) {
            POINT at{};
            GetCursorPos(&at);
            ScreenToClient(window, &at);
            if (starsBox.Contains(static_cast<float>(at.x), static_cast<float>(at.y))) {
                SetCursor(LoadCursorW(nullptr, IDC_HAND));
                return TRUE;
            }
        }
        break;
    case WM_ERASEBKGND:
        return 1;
    case WM_PAINT: {
        PAINTSTRUCT paint{};
        HDC dc = BeginPaint(window, &paint);
        Paint(window, dc);
        EndPaint(window, &paint);
        return 0;
    }
    case WM_CTLCOLORSTATIC:
    case WM_CTLCOLOREDIT:
    case WM_CTLCOLORLISTBOX: {
        HDC dc = reinterpret_cast<HDC>(wParam);
        SetTextColor(dc, Foreground);
        SetBkColor(dc, FieldBack);
        return reinterpret_cast<LRESULT>(fieldBrush);
    }
    case WM_DRAWITEM: {
        const auto& item = *reinterpret_cast<DRAWITEMSTRUCT*>(lParam);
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
                for (int id : {PlayButton, PreloadButton, LinkShaders}) EnableWindow(GetDlgItem(window, id), TRUE);
                SetStatus(window, done
                    ? L"Pré-carregamento concluído. Você já pode abrir o jogo."
                    : L"Pré-carregamento interrompido ou com erro. Você pode tentar novamente.");
            }
        }
        return 0;
    case DiagnosisFound:
        if (wParam > 0) {
            SetStatus(window, L"O launcher achou " + std::to_wstring(wParam) + L" coisa(s) simples para corrigir: Configurações → Jogo e cache → Verificar e corrigir.", L"VERIFICAR E CORRIGIR");
        }
        return 0;
    case VerifyDone: {
        std::unique_ptr<std::wstring> text(reinterpret_cast<std::wstring*>(lParam));
        packageBusy = false;
        EnableWindow(GetDlgItem(window, VerifyButton), TRUE);
        for (int row = 0; row < PartCount; ++row) EnableWindow(GetDlgItem(window, PartFirst + row), TRUE);
        SetStatus(window, *text, {});
        NextFetch(window);
        if (currentPage == 3) ShowParts(window);
        MessageBoxW(window, text->c_str(), L"ROCKSTCHE - verificar arquivos", MB_OK | MB_ICONINFORMATION);
        return 0;
    }
    case PartProgress:
        SetStatus(window, partDownloading + L": " + std::to_wstring(wParam) + L"%", {});
        return 0;
    case PackageDownloaded:
        packageReady = true;
        packageBusy = false;
        EnableWindow(GetDlgItem(window, VerifyButton), TRUE);
        for (int row = 0; row < PartCount; ++row) EnableWindow(GetDlgItem(window, PartFirst + row), TRUE);
        SetStatus(window, L"Pacote baixado. Clique em Instalar para colocar o que falta.", {});
        NextFetch(window);
        if (currentPage == 3) ShowParts(window);
        return 0;
    case RuntimeProgress:
        fetchedPercent = static_cast<int>(lParam);
        if (const int row = static_cast<int>(wParam); row == fetching && !fetchStop && row < static_cast<int>(parts.size())) {
            parts[row].shown = L"Baixando " + std::to_wstring(fetchedPercent) + L"%";
            if (currentPage == 3) {
                const RECT page{0, RowsTop, ClientW, BottomY};
                InvalidateRect(window, &page, FALSE);
            }
            SetStatus(window, std::wstring(L"Baixando ") + RuntimeOf(row)->name + L": " + std::to_wstring(fetchedPercent) + L"%", {});
        }
        return 0;
    case RuntimeDone: {
        // "" : in place; else what went wrong, or, given up by a click, nothing to tell.
        const std::unique_ptr<std::wstring> wrong(reinterpret_cast<std::wstring*>(lParam));
        const std::wstring name = RuntimeOf(static_cast<int>(wParam))->name;
        const bool stopped = fetchStop.exchange(false);
        fetching = -1;
        SetStatus(window, wrong->empty() ? name + L": instalado. Vale ao abrir o jogo."
                          : stopped ? L"Download cancelado: " + name + L"." : name + L": não foi instalado.", {});
        NextFetch(window);
        if (currentPage == 3) ShowParts(window);
        if (!wrong->empty() && !stopped) MessageBoxW(window, (name + L"\n\n" + *wrong).c_str(), L"ROCKSTCHE - componentes", MB_OK | MB_ICONWARNING);
        return 0;
    }
    case InstallerReady: {
        std::unique_ptr<std::wstring> text(reinterpret_cast<std::wstring*>(lParam));
        const int part = static_cast<int>(wParam % 100);
        if (wParam >= 100) installers[part] = InstallerFile(part);
        EnableWindow(GetDlgItem(window, PartFirst + part), TRUE);
        if (currentPage == 3) ShowParts(window);
        SetStatus(window, *text, {});
        return 0;
    }
    case GameEnded: {
        StandbyOff();
        DWORD result = 0;
        // Only a log of this start: an engine stopped before its first line leaves none.
        auto started = (std::filesystem::file_time_type::min)();
        if (gameProcess) {
            GetExitCodeProcess(gameProcess, &result);
            FILETIME created{}, exited{}, kernel{}, user{};
            if (GetProcessTimes(gameProcess, &created, &exited, &kernel, &user)) {
                started = std::filesystem::file_time_type(std::filesystem::file_time_type::duration(
                    (static_cast<long long>(created.dwHighDateTime) << 32) | created.dwLowDateTime));
            }
            CloseHandle(gameProcess);
            gameProcess = nullptr;
        }
        if (result != 0) {
            const std::wstring exitMessage = EndedMessage(result, started);
            ShowWindow(window, SW_SHOW);
            FillSettings(window);
            SetStatus(window, L"O motor foi encerrado. Confira os logs.", L"ERRO NO MOTOR");
            MessageBoxW(window, exitMessage.c_str(), L"ROCKSTCHE", MB_OK | MB_ICONERROR);
            return 0;
        }
        DestroyWindow(window);
        return 0;
    }
    case WM_COMMAND: {
        const int id = LOWORD(wParam);
        if (HIWORD(wParam) == CBN_SELCHANGE && id >= GraphicsFirst && id < GraphicsFirst + SettingCount) {
            SetPropW(reinterpret_cast<HWND>(lParam), L"Changed", reinterpret_cast<HANDLE>(1));
            try {
                SaveGraphics(window, ProfileFolder());
                SetStatus(window, std::wstring(Settings[id - GraphicsFirst].label) + L": " + Chosen(window, id - GraphicsFirst) +
                                      L". Salvo; vale ao abrir o jogo.");
            } catch (const std::exception&) {
                SetStatus(window, L"Não foi possível salvar a configuração.", L"ERRO AO SALVAR");
            }
            InvalidateRect(window, nullptr, FALSE);
            return 0;
        }
        // The shaders' disk: once a choice is made (the list closed on it),
        // not while the list is gone through.
        if (HIWORD(wParam) == CBN_SELENDOK && id == ShaderDiskCombo) {
            try {
                ChangeShaderDisk(window);
            } catch (const std::exception&) {
                MessageBoxW(window, L"Não foi possível trocar o disco dos shaders.", L"ROCKSTCHE", MB_OK | MB_ICONERROR);
                try { FillShaderDisks(window); } catch (const std::exception&) {}
            }
            return 0;
        }
        if (HIWORD(wParam) == CBN_SELCHANGE && (id == SaveProfileCombo || id == ProfilesCombo)) {
            try {
                wchar_t name[64]{};
                HWND combo = reinterpret_cast<HWND>(lParam);
                const auto selected = SendMessageW(combo, CB_GETCURSEL, 0, 0);
                if (selected > 0 && SendMessageW(combo, CB_GETLBTEXTLEN, selected, 0) < ARRAYSIZE(name)) {
                    SendMessageW(combo, CB_GETLBTEXT, selected, reinterpret_cast<LPARAM>(name));
                    if (SwitchProfile(window, name)) {
                        SetStatus(window, std::wstring(L"Perfil de save: ") + name + L". Já pode abrir o jogo.");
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
            if (id >= TabFirst && id < TabFirst + TabCount) {
                GoTo(window, id - TabFirst);
            } else if (id >= SideFirst && id < SideFirst + SideCount) {
                GoTo(window, 1, id - SideFirst);
            } else if (id == LinkProfiles) {
                GoTo(window, 2);
            } else if (id == LinkSettings) {
                GoTo(window, 1, 1);
            } else if (id == LinkFolder) {
                GoTo(window, 1, FolderSection);
            } else if (id == BrowseButton) {
                Browse(window);
                InvalidateRect(window, nullptr, FALSE);
            } else if (id == PlayButton) {
                Launch(window, false);
            } else if (id == PreloadButton || id == LinkShaders) {
                Launch(window, true);
            } else if (id == ImportSaveButton) {
                ImportSave(window);
            } else if (id == NewProfileButton) {
                NewProfile(window);
            } else if (id == VerifyButton) {
                CheckAndFix(window, VerifyButton);
            } else if (id == AdviseButton || id == AdviseHomeButton) {
                ConfigureForThisPc(window);
            } else if (id == ScanButton) {
                ShowParts(window);
                SetStatus(window, L"Componentes conferidos agora.", {});
            } else if (id == FetchAllButton) {
                FetchPart(window, -1);
            } else if (id >= PartFirst && id < PartFirst + PartCount) {
                FetchPart(window, id - PartFirst);
            } else if (id == LogsButton || id == ErrorLogsButton) {
                OpenFolder(ProfileFolder() / L"logs");
            } else if (id == UpdateButton) {
                if (updateState == UpdateState::Available) {
                    ApplyUpdate(window, updateInfo);
                } else if (updateState == UpdateState::Current || updateState == UpdateState::Unknown) {
                    updateAsked = true;
                    StartUpdateCheck(window);
                }
            } else if (id == SavesFolderButton) {
                OpenFolder(TitleFolder() / L"saves");
            }
        } catch (const std::exception&) {
            MessageBoxW(window, L"Não foi possível acessar os arquivos do jogo ou salvar as configurações.",
                        L"ROCKSTCHE", MB_OK | MB_ICONERROR);
        }
        return 0;
    }
    case WM_CLOSE:
        if (fetching >= 0 && MessageBoxW(window, L"Um componente ainda está sendo baixado. Fechar assim mesmo?", L"ROCKSTCHE", MB_YESNO | MB_DEFBUTTON2 | MB_ICONQUESTION) != IDYES) return 0;
        break;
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
            const auto path = LauncherFolder() / L"rockstche-capa.png";
            if (std::filesystem::is_regular_file(path)) {
                banner = std::make_unique<Gdiplus::Image>(path.c_str());
            }
        } catch (const std::exception&) {
            // Without the picture, a gradient with the name.
        }
    }
    backgroundBrush = CreateSolidBrush(Background);
    fieldBrush = CreateSolidBrush(FieldBack);
    buttonFont = CreateFontW(-17, 0, 0, 0, FW_SEMIBOLD, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                             0, 0, CLEARTYPE_QUALITY, 0, L"Segoe UI");
    controlFont = CreateFontW(-15, 0, 0, 0, FW_NORMAL, FALSE, FALSE, FALSE, DEFAULT_CHARSET,
                              0, 0, CLEARTYPE_QUALITY, 0, L"Segoe UI");
    WNDCLASSW windowClass{};
    windowClass.hInstance = instance;
    windowClass.lpfnWndProc = WindowProc;
    windowClass.lpszClassName = L"ScarlettLauncherWindow";
    windowClass.hCursor = LoadCursorW(nullptr, IDC_ARROW);
    windowClass.hbrBackground = backgroundBrush;
    // The mark in the title bar and on the taskbar: the launcher's own (rockstche.rc).
    windowClass.hIcon = LoadIconW(instance, MAKEINTRESOURCEW(1));
    if (!RegisterClassW(&windowClass)) {
        return 1;
    }
    constexpr DWORD style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
    RECT frame{0, 0, ClientW, ClientH};
    AdjustWindowRectEx(&frame, style, FALSE, 0);
    const wchar_t* windowTitle = TrialProfile().empty() ? L"ROCKSTCHE" : L"ROCKSTCHE - teste do motor novo";
    HWND window = CreateWindowW(windowClass.lpszClassName, windowTitle, style,
        CW_USEDEFAULT, CW_USEDEFAULT, frame.right - frame.left, frame.bottom - frame.top, nullptr, nullptr, instance, nullptr);
    if (!window) {
        return 1;
    }
    // A dark title bar in the launcher's colour (Windows 11; older ones ignore it).
    const BOOL dark = TRUE;
    DwmSetWindowAttribute(window, 20 /* DWMWA_USE_IMMERSIVE_DARK_MODE */, &dark, sizeof dark);
    const COLORREF caption = BarBack;
    DwmSetWindowAttribute(window, 35 /* DWMWA_CAPTION_COLOR */, &caption, sizeof caption);
    ShowWindow(window, show);
    MSG message{};
    while (GetMessageW(&message, nullptr, 0, 0) > 0) {
        // The wheel (and Page Up and Down) over a closed list changed its choice unseen, and
        // saved it: only an open one takes them, the page the others.
        const bool ours = message.hwnd == window || IsChild(window, message.hwnd);
        if (ours && message.message == WM_MOUSEWHEEL && !ListOpen(window)) {
            SendMessageW(window, WM_MOUSEWHEEL, message.wParam, message.lParam);
            continue;
        }
        if (ours && message.message == WM_KEYDOWN && (message.wParam == VK_PRIOR || message.wParam == VK_NEXT) && !ListOpen(window)) {
            SendMessageW(window, ScrollKey, message.wParam == VK_PRIOR ? static_cast<WPARAM>(-1) : 1, 0);
            continue;
        }
        if (!IsDialogMessageW(window, &message)) {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    banner.reset();
    if (imageToken) Gdiplus::GdiplusShutdown(imageToken);
    DeleteObject(buttonFont);
    DeleteObject(controlFont);
    DeleteObject(fieldBrush);
    DeleteObject(backgroundBrush);
    return static_cast<int>(message.wParam);
}
