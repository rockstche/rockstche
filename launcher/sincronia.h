// The launcher's choices (scarlett-pc-settings.txt) and F10's (rockstche.ini), kept as one.
//
// The engine puts a choice of the launcher's into F10's file only where it is another than
// the one it gave last (launcher-escolhas.txt). So, at each opening of the launcher, an
// option that F10's file has otherwise than as it was given was changed in the game: the
// launcher's line becomes that, and "given last" with it, for the engine not to put the
// old one back. One not changed in the game keeps the launcher's line, given or still to
// give.
//
// Only text here, no Windows calls: tested alone (teste-sincronia.cpp).
#pragma once

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <map>
#include <string>
#include <vector>

namespace sincronia {

using Values = std::map<std::string, std::string>;

// Before the key of an option of F10's, in the launcher's lines.
inline const std::string Line = "RTCHE_OPCAO_";
// What the earlier engine's F10 wrote over the launcher's choices.
inline const std::string Older = "RTCHE_JOGO_ROCKSTCHE_";

// An option of F10's that a list of the launcher shows, with that list's values. `usual`:
// the one a list never chosen stands for ("": none of them).
struct Option {
    std::string key, usual;
    std::vector<std::string> values;
};

inline std::string Of(const Values& from, const std::string& key)
{
    const auto at = from.find(key);
    return at == from.end() ? std::string() : at->second;
}

inline Values Read(const std::vector<std::string>& lines)
{
    Values out;
    for (const auto& line : lines) {
        const auto equals = line.find('=');
        if (equals != std::string::npos && equals > 0) out[line.substr(0, equals)] = line.substr(equals + 1);
    }
    return out;
}

// The file's lines with the values of `now`: one whose key is gone goes, another's value
// takes its place, a new one comes last. Lines that say nothing stay. Of a key said twice
// the last one counts, and it alone stays.
inline std::vector<std::string> Rewrite(const std::vector<std::string>& old, const Values& now)
{
    std::vector<std::string> out;
    Values left = now;
    std::map<std::string, size_t> last;
    for (size_t i = 0; i < old.size(); ++i) {
        const auto equals = old[i].find('=');
        if (equals != std::string::npos && equals > 0) last[old[i].substr(0, equals)] = i;
    }
    for (size_t i = 0; i < old.size(); ++i) {
        const auto equals = old[i].find('=');
        if (equals == std::string::npos || equals == 0) {
            out.push_back(old[i]);
            continue;
        }
        const auto key = old[i].substr(0, equals);
        const auto at = left.find(key);
        if (last[key] != i || at == left.end()) continue;
        out.push_back(key + "=" + at->second);
        left.erase(at);
    }
    for (const auto& [key, value] : left) out.push_back(key + "=" + value);
    return out;
}

struct Mode { const char* line; const char* f10; double scale; };
inline constexpr Mode Modes[] = {
    {"nativo", "native", 1.0}, {"ultraqualidade", "ultra quality", 0.77}, {"qualidade", "quality", 2.0 / 3.0},
    {"equilibrio", "balanced", 0.58}, {"desempenho", "performance", 0.5}, {"ultradesempenho", "ultra performance", 1.0 / 3.0}};

// A generator and its count (2x, 3x, 4x) as the launcher's "Geração de quadros" says them.
inline std::string Generator(const std::string& maker, const std::string& count)
{
    const char n = count.empty() ? '2' : count[0];
    if (maker == "xess") return std::string("xess") + n;
    if (maker == "dlss") return n == '2' ? "dlss" : std::string("dlss") + n;
    if (maker == "chimasnet") return n == '2' ? "chimas" : "chimas3";
    return "fsr3";
}

// What the engine takes from the lines at a start (play.rs, `choices`): F10's keys and words.
inline Values Gives(const Values& lines, bool nvidia)
{
    Values out;
    const std::string part = Of(lines, "RTCHE_QUALIDADE"), upscaler = Of(lines, "RTCHE_UPSCALER");
    const std::string making = Of(lines, "RTCHE_FG").empty() ? "0" : Of(lines, "RTCHE_FG");
    const auto starts = [&](const char* with) { return making.rfind(with, 0) == 0; };
    if (part == "desligado" && making == "0") out["upscaler"] = "off";
    else if (upscaler == "dlss" || upscaler == "xess") out["upscaler"] = upscaler;
    else if (upscaler == "fsr" || upscaler == "fsr31" || upscaler == "chimas") out["upscaler"] = "fsr";
    else out["upscaler"] = nvidia ? "dlss" : "fsr";
    out["upscaler_mode"] = "native";
    for (const auto& mode : Modes) {
        if (part == mode.line) out["upscaler_mode"] = mode.f10;
    }
    if (starts("fsr") || starts("xess") || starts("dlss") || starts("chimas")) {
        out["frame_generation"] = starts("fsr") ? "2x" : making.back() == '3' ? "3x" : making.back() == '4' ? "4x" : "2x";
        out["frame_generator"] = starts("chimas") ? "chimasnet" : starts("xess") ? "xess" : starts("dlss") ? "dlss" : "fsr";
    } else {
        out["frame_generation"] = "off";
    }
    const auto fps = Of(lines, "RTCHE_FPS");
    out["frame_rate"] = fps.empty() ? "60" : fps == "300" ? "unlimited" : fps;
    out["display_mode"] = Of(lines, "RTCHE_WINDOW") == "windowed" ? "windowed" : "borderless";
    for (const auto& [key, value] : lines) {
        if (key.rfind(Line, 0) == 0 && !value.empty()) out[key.substr(Line.size())] = value;
    }
    return out;
}

inline bool Number(std::string text, double& number)
{
    if (!text.empty() && text.back() == '%') text.pop_back();
    char* end = nullptr;
    number = std::strtod(text.c_str(), &end);
    return !text.empty() && end && *end == '\0';
}

// `value` in the words of a list: as it is, or the one that means the same ("0" and
// "off", "1.0" and "1"); "" where the list has none.
inline std::string Fit(const std::vector<std::string>& values, const std::string& value)
{
    const auto has = [&](const std::string& text) { return std::find(values.begin(), values.end(), text) != values.end(); };
    if (value.empty() || has(value)) return value;
    double number = 0;
    const bool counts = Number(value, number);
    if (counts) {
        for (const auto& one : values) {
            double other = 0;
            if (Number(one, other) && std::fabs(other - number) < 1e-6) return one;
        }
    }
    if ((value == "off" || (counts && number == 0)) && has("off")) return "off";
    if ((value == "off") && has("0")) return "0";
    if ((value == "on" || (counts && number == 1)) && has("on")) return "on";
    return {};
}

// The lines of the earlier engine's F10 and of older launchers, as the lines of now.
// `sizes`: the values of the resolution's list. `keys`: what goes to the file of the
// mouse and the keys instead. `panel`: F10's file has the F3 panel on.
inline void TakeOlder(Values& lines, const std::vector<std::string>& sizes, const std::vector<Option>& options, bool panel, Values& keys)
{
    const auto said = [&](const char* variable) { return lines.count(Older + variable) != 0; };
    const auto game = [&](const char* variable) { return Of(lines, Older + variable); };
    const auto gone = [&](std::initializer_list<const char*> variables) {
        for (const char* variable : variables) lines.erase(Older + variable);
    };
    const auto own = [&](const char* key) { return Of(lines, key); };

    // Up to 1.33.2 one line, RTCHE_FSR, said the size and the part of it both.
    if (lines.count("RTCHE_FSR")) {
        struct Both { const char* value; const char* size; const char* part; };
        static constexpr Both olds[] = {
            {"nativo", "2560x1440", "nativo"}, {"qualidade", "2560x1440", "qualidade"}, {"equilibrio", "2560x1440", "equilibrio"},
            {"desempenho", "2560x1440", "desempenho"}, {"1080nativo", "1920x1080", "desligado"}, {"720p1080", "1920x1080", "qualidade"},
            {"4kqualidade", "3840x2160", "qualidade"}, {"4kdesempenho", "3840x2160", "desempenho"},
            {"uw1440", "3440x1440", "nativo"}, {"uw1440qualidade", "3440x1440", "qualidade"}};
        for (const auto& old : olds) {
            if (own("RTCHE_FSR") != old.value) continue;
            lines["RTCHE_RESOLUCAO"] = old.size;
            lines["RTCHE_QUALIDADE"] = old.part;
        }
        lines.erase("RTCHE_FSR");
    }
    // The picture's size. (An empty line, of 1.24.0 and before, meant the game's own.)
    if (said("RESOLUTION")) {
        const auto size = game("RESOLUTION").empty() ? std::string("3840x2160") : game("RESOLUTION");
        if (std::find(sizes.begin(), sizes.end(), size) != sizes.end()) lines["RTCHE_RESOLUCAO"] = size;
    }
    // What enlarges it, and from how much.
    if (own("RTCHE_UPSCALER") == "chimas") lines["RTCHE_UPSCALER"] = "fsr";
    const auto upscaler = game("UPSCALER");
    if (upscaler == "fsr" || upscaler == "dlss" || upscaler == "xess") {
        const auto version = game("FSR_VERSION");
        const bool lighter = version == "3.1" || (version.empty() && own("RTCHE_UPSCALER") == "fsr31");
        lines["RTCHE_UPSCALER"] = upscaler == "fsr" && lighter ? "fsr31" : upscaler;
        if (own("RTCHE_QUALIDADE") == "desligado") lines["RTCHE_QUALIDADE"] = "nativo";
    }
    if (said("UPSCALER_SCALE") && upscaler != "off" && own("RTCHE_QUALIDADE") != "desligado") {
        const auto text = game("UPSCALER_SCALE").empty() ? std::string("0.5") : game("UPSCALER_SCALE");
        const double scale = std::atof(text.c_str());
        const Mode* nearest = &Modes[0];
        for (const auto& mode : Modes) {
            if (std::fabs(mode.scale - scale) < std::fabs(nearest->scale - scale)) nearest = &mode;
        }
        if (scale > 0) lines["RTCHE_QUALIDADE"] = nearest->line;
    }
    if (upscaler == "off") lines["RTCHE_QUALIDADE"] = "desligado";
    // Generated frames.
    if (const auto each = game("FRAME_GENERATION"), maker = game("FRAME_GENERATOR"); each == "off") {
        lines["RTCHE_FG"] = "0";
    } else if (!each.empty() || !maker.empty()) {
        const auto before = own("RTCHE_FG");
        const bool was = !before.empty() && before != "0";
        // (A maker picked with generation off: still off.)
        if (!each.empty() || was) {
            const Values gave = Gives(lines, false);
            const auto who = !maker.empty() ? maker : was ? Of(gave, "frame_generator") : std::string("fsr");
            const auto count = !each.empty() ? each : was ? Of(gave, "frame_generation") : std::string("2x");
            lines["RTCHE_FG"] = Generator(who, count);
        }
    }
    if (own("RTCHE_FG") == "fsr4") lines["RTCHE_FG"] = "fsr3"; // one entry now: the engine takes what the card has
    if (const auto fps = game("FRAME_RATE"); !fps.empty()) lines["RTCHE_FPS"] = fps;
    if (const auto whole = game("BORDERLESS"); whole == "on" || whole == "off") lines["RTCHE_WINDOW"] = whole == "on" ? "borderless" : "windowed";
    gone({"RESOLUTION", "UPSCALER", "UPSCALER_SCALE", "FSR_VERSION", "FRAME_GENERATION", "FRAME_GENERATOR", "XESS_FG",
          "FRAME_RATE", "BORDERLESS", "CHIMAS_UPSCALER"});

    // Those that are options of their own now.
    struct Same { const char* variable; const char* key; };
    static constexpr Same sames[] = {
        {"SHARPENING", "upscaler_sharpening"}, {"FRAME_PACING", "frame_pacing"}, {"ANTILAG2", "anti_lag"}, {"FIRST_PERSON", "first_person"},
        {"DARK_EDGES", "dark_edges"}, {"TEXTURE_DETAIL", "texture_detail"}, {"CROWD_DENSITY", "crowd_density"},
        {"TRAFFIC_DENSITY", "traffic_density"}, {"DRAW_SCALE", "draw_scale"}};
    for (const auto& same : sames) {
        const auto value = game(same.variable);
        gone({same.variable});
        const auto option = std::find_if(options.begin(), options.end(), [&](const Option& one) { return one.key == same.key; });
        if (value.empty() || option == options.end()) continue;
        // (The earlier engine's "off" is not taken: here it lets the frames' lengths jump.)
        if (option->key == "frame_pacing" && value == "off") continue;
        const auto fit = Fit(option->values, value);
        if (!fit.empty() && fit != option->usual) lines[Line + same.key] = fit;
    }
    // "Sem cortes na imagem" is what "Sincronização vertical" does here.
    if (const auto whole = game("NO_TEARING"); whole == "1" || whole == "on") lines["RTCHE_VAR_VSYNC"] = "1";
    gone({"NO_TEARING"});
    // The mouse's: in the keys' file now. 1.0 was the usual speed, as 0.0015 is.
    const auto speed = !game("MOUSE_SCALE").empty() ? game("MOUSE_SCALE") : own("RTCHE_MOUSE");
    if (const double times = std::atof(speed.c_str()); times > 0 && std::fabs(times - 1) > 0.01) {
        const auto option = std::find_if(options.begin(), options.end(), [](const Option& one) { return one.key == "AimSensitivity"; });
        double best = 1e9;
        for (const auto& value : option == options.end() ? std::vector<std::string>{} : option->values) {
            const double off = std::fabs(std::atof(value.c_str()) - 0.0015 * times);
            if (off < best) {
                best = off;
                keys["AimSensitivity"] = value;
            }
        }
    }
    const auto turned = !game("MOUSE_INVERT_Y").empty() ? game("MOUSE_INVERT_Y") : own("RTCHE_INVERT");
    if (turned == "on" || turned == "1") keys["InvertY"] = "1";
    gone({"MOUSE_SCALE", "MOUSE_INVERT_Y"});
    lines.erase("RTCHE_MOUSE");
    lines.erase("RTCHE_INVERT");
    // Values the lists have no more.
    if (own("RTCHE_TEXTURAS") == "jogo") lines.erase("RTCHE_TEXTURAS");
    if (own("RTCHE_PANEL") == "1") {
        if (panel) lines.erase("RTCHE_PANEL"); // it opens as it was left
        else lines["RTCHE_PANEL"] = "simples";
    }
}

// Takes what F10 changed since the engine gave the launcher's choices (`given`) into the
// launcher's lines. `f10`: F10's file, "default" where an option is at its own.
inline void TakeF10(Values& lines, const Values& f10, Values& given, const std::vector<Option>& options, bool nvidia)
{
    const auto now = [&](const std::string& key) {
        const auto value = Of(f10, key);
        return value == "default" ? std::string() : value;
    };
    const auto changed = [&](const std::string& key) { return now(key) != Of(given, key); };

    // Five options, and the generator's maker, are in lists of the launcher's own words.
    std::vector<std::string> taken;
    const auto took = [&](std::initializer_list<const char*> keys) { taken.insert(taken.end(), keys.begin(), keys.end()); };
    if (changed("upscaler") || changed("upscaler_mode")) {
        const auto maker = now("upscaler"), mode = now("upscaler_mode");
        if (maker == "off") {
            lines["RTCHE_QUALIDADE"] = "desligado";
        } else {
            if (maker.empty()) lines.erase("RTCHE_UPSCALER");
            // (F10 says "fsr" for both of FSR's versions: the lighter one chosen here stays.)
            else if (maker != "fsr" || Of(lines, "RTCHE_UPSCALER") != "fsr31") lines["RTCHE_UPSCALER"] = maker;
            lines.erase("RTCHE_QUALIDADE");
            for (const auto& one : Modes) {
                if (mode == one.f10) lines["RTCHE_QUALIDADE"] = one.line;
            }
        }
        took({"upscaler", "upscaler_mode"});
    }
    const auto each = now("frame_generation"), maker = now("frame_generator");
    const bool on = !each.empty() && each != "off";
    if (changed("frame_generation") || (on && changed("frame_generator"))) {
        lines["RTCHE_FG"] = on ? Generator(maker.empty() ? (nvidia ? "dlss" : "fsr") : maker, each) : "0";
        took({"frame_generation", "frame_generator"});
    }
    if (changed("frame_rate")) {
        const auto fps = now("frame_rate");
        if (fps.empty()) lines.erase("RTCHE_FPS");
        else lines["RTCHE_FPS"] = fps == "unlimited" ? "300" : fps;
        took({"frame_rate"});
    }
    if (changed("display_mode")) {
        if (now("display_mode").empty()) lines.erase("RTCHE_WINDOW");
        else lines["RTCHE_WINDOW"] = now("display_mode");
        took({"display_mode"});
    }

    // Every other one: a line of its own, under its own name.
    static const std::vector<std::string> words = {"upscaler", "upscaler_mode", "frame_generation", "frame_generator", "frame_rate", "display_mode"};
    std::vector<std::string> keys;
    const auto add = [&](const std::string& key) {
        if (std::find(words.begin(), words.end(), key) == words.end() && std::find(keys.begin(), keys.end(), key) == keys.end()) keys.push_back(key);
    };
    for (const auto& option : options) add(option.key);
    for (const auto& [key, value] : lines) {
        if (key.rfind(Line, 0) == 0) add(key.substr(Line.size()));
    }
    for (const auto& [key, value] : given) add(key);
    for (const auto& key : keys) {
        if (!changed(key)) continue;
        const auto value = now(key);
        const auto option = std::find_if(options.begin(), options.end(), [&](const Option& one) { return one.key == key; });
        if (value.empty() || (option != options.end() && value == option->usual)) lines.erase(Line + key);
        else lines[Line + key] = value;
        if (value.empty()) given.erase(key);
        else given[key] = value;
    }

    // "Given last" as the lines say it now: the engine has nothing to put over F10's.
    // (Back at F10's default: the launcher's own usual value is to be given again.)
    const Values gives = Gives(lines, nvidia);
    for (const auto& key : taken) {
        const auto value = Of(gives, key);
        if (value.empty() || now(key).empty()) given.erase(key);
        else given[key] = value;
    }
}

} // namespace sincronia
