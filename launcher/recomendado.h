// What the launcher recommends for a PC: the choices that bring it near 30 real
// frames a second. Only rules, no Windows calls: tested alone, with cards made up.
// The bounds come from logs (no frame generation): RX 7800 XT 35 FPS at 1440p with
// the scene at 960 lines, 44 at 1080p with the scene at 720p; RX 9060 XT 26 to 38 at the
// latter; RTX 3060 11 to 22.
// The cards' tiers are adapted from another port of the same code, GPL-3.
#pragma once

#include <algorithm>
#include <cwctype>
#include <string>
#include <vector>

namespace recomendado {

struct Pc {
    std::wstring card;
    unsigned long long cardMB = 0;
    std::wstring processor;
    unsigned threads = 0;
    unsigned long long ramMB = 0;
    int width = 0, height = 0, hz = 0;
};

enum class Tier { Low, Entry, Mid, High };

// One choice. In the launcher's profile, "" takes the line away (the default); in the
// F10 menu's file (`f10`), the value is the option's own text.
struct Pick {
    std::string key;
    std::string value;
    bool f10 = false;
};

inline std::wstring Upper(std::wstring text)
{
    std::transform(text.begin(), text.end(), text.begin(), [](wchar_t c) { return static_cast<wchar_t>(std::towupper(c)); });
    return text;
}

inline bool Has(const std::wstring& text, const wchar_t* part) { return text.find(part) != std::wstring::npos; }

// The number that follows `name` in the card's name ("RX 7800 XT": 7800), or 0.
inline int NumberAfter(const std::wstring& card, const std::wstring& name)
{
    for (size_t at = card.find(name); at != std::wstring::npos; at = card.find(name, at + 1)) {
        size_t i = at + name.size();
        while (i < card.size() && card[i] == L' ') ++i;
        int number = 0;
        for (int digits = 0; i < card.size() && card[i] >= L'0' && card[i] <= L'9' && digits < 5; ++i, ++digits) {
            number = number * 10 + (card[i] - L'0');
        }
        if (number) return number;
    }
    return 0;
}

inline Tier TierOf(const std::wstring& name)
{
    const std::wstring card = Upper(name);
    const bool ti = Has(card, L" TI"), xt = Has(card, L" XT");
    Tier tier = Tier::Mid;
    if (const int rtx = NumberAfter(card, L"RTX"); rtx >= 2000 && rtx < 10000) {
        const int series = rtx / 1000, model = rtx % 1000;
        if (series == 2) tier = model < 70 ? Tier::Entry : Tier::Mid;
        else if (model <= 50) tier = Tier::Entry;
        else if (series <= 4 && model == 60 && !ti) tier = Tier::Entry;
        else if (series == 3) tier = model < 80 ? Tier::Mid : Tier::High;
        else tier = model < 70 ? Tier::Mid : Tier::High;
    } else if (Has(card, L"GTX")) {
        tier = Tier::Low;
    } else if (const int rx = NumberAfter(card, L"RX"); rx) {
        if (rx < 6600) tier = Tier::Low;
        else if (rx < 6700) tier = Tier::Entry;
        else if (rx < 6800 || (rx == 6800 && !xt)) tier = Tier::Mid;
        else if (rx < 7000) tier = Tier::High;
        else if (rx < 7700) tier = Tier::Entry;
        else if (rx < 7800) tier = Tier::Mid;
        else if (rx < 9000) tier = Tier::High;
        else tier = rx < 9070 ? Tier::Mid : Tier::High;
    } else if (Has(card, L"ARC")) {
        tier = Tier::Entry;
    } else if (Has(card, L"INTEL") || Has(card, L"RADEON")) {
        tier = Tier::Low; // a processor's own graphics
    }
    // A laptop's card has its power held down.
    const bool laptop = Has(card, L"LAPTOP") || Has(card, L"MOBILE") || Has(card, L"MAX-Q") ||
                        (Has(card, L"RX ") && (Has(card, L"0M") || Has(card, L"0S")));
    if (laptop && tier != Tier::Low) tier = static_cast<Tier>(static_cast<int>(tier) - 1);
    return tier;
}

// `frames`: what the launcher's "Geração de quadros" says now ("": never chosen).
inline std::vector<Pick> For(const Pc& pc, const std::string& frames)
{
    const std::wstring card = Upper(pc.card);
    const Tier tier = TierOf(pc.card);
    const bool rtx = Has(card, L"RTX");
    const bool amd = Has(card, L"RADEON") || Has(card, L"AMD");
    const bool rdna4 = amd && NumberAfter(card, L"RX") >= 9000;
    const bool tight = pc.cardMB > 0 && pc.cardMB < 10 * 1024;
    const bool wide = pc.height > 0 && pc.width * 10 > pc.height * 21; // past 21:10, an ultrawide
    const bool large = pc.height > 1200;

    // The picture's size and the part of it that is drawn.
    std::string size = "1920x1080", part;
    if (wide && tier >= Tier::Mid) size = "3440x1440", part = "qualidade";
    else if (tier == Tier::High) {
        // 4K takes memory too: 16 GB fills at 1440p already.
        if (pc.height >= 2000 && pc.cardMB >= 19 * 1024) size = "3840x2160", part = "desempenho";
        else size = large ? "2560x1440" : "1920x1080", part = "qualidade";
    } else if (tier == Tier::Mid) {
        if (large) size = "2560x1440", part = "desempenho";
        else part = "qualidade";
    } else part = tier == Tier::Entry ? "equilibrio" : "desempenho";
    std::vector<Pick> out{{"RTCHE_RESOLUCAO", size}, {"RTCHE_QUALIDADE", part}};
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_RESOLUTION", ""}); // F10's lines: the lists' own
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_UPSCALER", ""});
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_UPSCALER_SCALE", ""});
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_FSR_VERSION", ""});
    // DLSS by default on an RTX. FSR 4 where it is light (RX 9000) or there is room for
    // it; FSR 3.1 was 4 FPS faster on an RX 7800 XT.
    out.push_back({"RTCHE_UPSCALER", rtx ? "" : rdna4 || (amd && tier == Tier::High) ? "fsr" : "fsr31"});
    out.push_back({"RTCHE_CONSOLE", ""});
    out.push_back({"RTCHE_TEXTURAS", ""}); // automatic, by the card's memory
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_TEXTURE_DETAIL", pc.cardMB > 0 && pc.cardMB < 7 * 1024 ? "1 level down" : ""});
    // Generated frames take memory; a choice made already stays.
    if (tight) out.push_back({"RTCHE_FG", "0"});
    else if (frames.empty() && amd && tier >= Tier::Mid) out.push_back({"RTCHE_FG", "fsr3"});

    // F10: people and cars by the processor and the card, distance by the card.
    int people = pc.threads == 0 || pc.threads > 8 ? 100 : pc.threads > 4 ? 75 : 50;
    if (Has(Upper(pc.processor), L"XEON") && Has(Upper(pc.processor), L"E5-")) people = (std::min)(people, 75); // many threads, each slow
    if (tier == Tier::Entry) people = (std::min)(people, 75);
    if (tier == Tier::Low) people = (std::min)(people, 50);
    const std::string crowd = people == 100 ? "" : std::to_string(people) + "%";
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_CROWD_DENSITY", crowd});
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_TRAFFIC_DENSITY", crowd});
    out.push_back({"RTCHE_JOGO_ROCKSTCHE_DRAW_SCALE", tier == Tier::Low ? "60%" : tier == Tier::Entry ? "70%" : ""});
    // (The game asks for high shadows; medium is what a lighter port ships with.)
    // An RX 9060 XT with 16 GB keeps the game's own: same frame rate reported, better picture.
    const char* shadows = tier == Tier::High || (rdna4 && tier == Tier::Mid && pc.cardMB >= 12 * 1024) ? "default" : tier == Tier::Low ? "low" : "medium";
    out.push_back({"directional_shadow_quality", shadows, true});
    out.push_back({"local_shadow_quality", shadows, true});
    out.push_back({"shadow_grass_shadows", tier <= Tier::Entry ? "low" : "default", true});
    return out;
}

} // namespace recomendado
