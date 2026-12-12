#include <hyprlang.hpp>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <filesystem>
#include <stdexcept>
#include <vector>

namespace fs = std::filesystem;
using Hyprlang::INT;

// Plain C ABI mirrored by Raw in config.rs. No borrowed C++ strings escape.
struct Settings {
    int64_t border, background, width, size, weight, threshold, title, instructions, dimensions;
    char family[256];
};

namespace {
// Hyprlang keyword callbacks have no userdata argument. Keep their context
// scoped to the synchronous parse, including nested source files.
struct Parser {
    Hyprlang::CConfig config;
    std::vector<fs::path> files;
    static thread_local Parser* active;

    // An empty stream is treated as a missing config by libhyprlang 0.6.8.
    explicit Parser(const char* path) : config(*path ? path : "# defaults\n", {.pathIsStream = !*path}) {
        if (*path)
            files.push_back(fs::canonical(path));
        config.addConfigValue("appearance:border_color", INT{0xff89b4fa});
        config.addConfigValue("appearance:background_color", INT{0x9411111b});
        config.addConfigValue("appearance:border_width", INT{3});
        config.addConfigValue("appearance:font_family", "Sans");
        config.addConfigValue("appearance:font_size", INT{14});
        config.addConfigValue("appearance:font_weight", INT{600});
        config.addConfigValue("selection:drag_threshold", INT{6});
        config.addConfigValue("labels:show_window_title", INT{1});
        config.addConfigValue("labels:show_instructions", INT{1});
        config.addConfigValue("labels:show_dimensions", INT{1});
        config.registerHandler(source, "source", {});
        config.commence();
        active = this;
    }
    ~Parser() { active = nullptr; }

    static Hyprlang::CParseResult source(const char*, const char* value) {
        Hyprlang::CParseResult result;
        try {
            auto& stack = active->files;
            if (stack.empty() || stack.size() >= 32)
                throw std::runtime_error("source nesting limit reached");
            fs::path path(value);
            if (path.string().starts_with("~/")) {
                const auto home = std::getenv("HOME");
                if (!home)
                    throw std::runtime_error("HOME is not set");
                path = fs::path(home) / path.string().substr(2);
            }
            path = fs::canonical(stack.back().parent_path() / path);
            for (const auto& file : stack)
                if (file == path)
                    throw std::runtime_error("recursive source: " + path.string());
            stack.push_back(path);
            auto parsed = active->config.parseFile(path.c_str());
            stack.pop_back();
            if (parsed.error)
                result.setError(parsed.getError());
        } catch (const std::exception& e) {
            result.setError(e.what());
        }
        return result;
    }

    void load(Settings& out) {
        auto result = config.parse();
        if (result.error)
            throw std::runtime_error(result.getError());
        auto get = [this](const char* key) { return std::any_cast<INT>(config.getConfigValue(key)); };
        out.border = get("appearance:border_color");
        out.background = get("appearance:background_color");
        out.width = get("appearance:border_width");
        out.size = get("appearance:font_size");
        out.weight = get("appearance:font_weight");
        out.threshold = get("selection:drag_threshold");
        out.title = get("labels:show_window_title");
        out.instructions = get("labels:show_instructions");
        out.dimensions = get("labels:show_dimensions");
        auto family = std::any_cast<Hyprlang::STRING>(config.getConfigValue("appearance:font_family"));
        if (!family || !*family || std::strlen(family) >= sizeof(out.family))
            throw std::runtime_error("font_family must be 1–255 bytes");
        std::strcpy(out.family, family);
    }
};
thread_local Parser* Parser::active = nullptr;
}

extern "C" int picker_config(const char* path, Settings* out, char* error, size_t capacity) noexcept {
    try {
        Parser(path).load(*out);
        return 0;
    } catch (const std::exception& e) {
        std::snprintf(error, capacity, "%s", e.what());
    } catch (...) {
        std::snprintf(error, capacity, "unknown libhyprlang error");
    }
    return 1;
}
