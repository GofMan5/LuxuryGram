"""Regression checks for issue #4 (Windows rare Unicode script font fallback)."""
from pathlib import Path
import tempfile

from library_regressions import cpp, function, source

FONT = 'Telegram/lib_ui/ui/style/style_core_font.cpp'


def check(root, read=source):
    src = read(FONT)

    helper = function(src, 'void EnsureWindowsUnicodeFallbacks(const QString &family)')
    resolve = function(src, 'FontResolveResult ResolveFont(')
    start = function(src, 'void StartFonts()')

    assert '[[nodiscard]] void EnsureWindowsUnicodeFallbacks' not in src
    assert '#ifdef Q_OS_WIN\nvoid EnsureWindowsUnicodeFallbacks(' in src or '#ifdef Q_OS_WIN\r\nvoid EnsureWindowsUnicodeFallbacks(' in src
    assert '#ifdef Q_OS_WIN' in resolve
    for family in (
        'u"Ebrima"_q',
        'u"Nirmala UI"_q',
        'u"Segoe UI Historic"_q',
        'u"Sans Serif Collection"_q',
        'u"Segoe UI Symbol"_q',
        'u"Cambria Math"_q',
    ):
        assert family in helper, f'missing candidate {family}'
    assert helper.index('u"Nirmala UI"_q') < helper.index('u"Segoe UI Historic"_q')
    assert helper.index('u"Segoe UI Historic"_q') < helper.index('u"Sans Serif Collection"_q')
    assert 'QFont::insertSubstitutions(family, toAppend);' in helper
    assert 'Processed.insert(key)' in helper
    assert 'EnsureWindowsUnicodeFallbacks(font.family());' in resolve
    assert 'EnsureWindowsUnicodeFallbacks(name);' in start

    # Verify deduplication and order preservation logic in compiled C++20.
    cpp(root, 'windows_unicode_fallback_logic', r'''
#include <algorithm>
#include <cassert>
#include <cctype>
#include <iostream>
#include <set>
#include <string>
#include <vector>

std::string Lower(std::string s) {
	for (char &ch : s) {
		ch = char(std::tolower(static_cast<unsigned char>(ch)));
	}
	return s;
}

std::vector<std::string> FilterFallbacksToAppend(
		const std::string &family,
		const std::set<std::string> &installedLower,
		const std::vector<std::string> &existingSubstitutes) {
	static const std::vector<std::string> kCandidates = {
		"Ebrima",
		"Nirmala UI",
		"Segoe UI Historic",
		"Sans Serif Collection",
		"Segoe UI Symbol",
		"Cambria Math",
	};
	const std::string key = Lower(family);
	std::set<std::string> existingLower;
	for (const auto &entry : existingSubstitutes) {
		existingLower.insert(Lower(entry));
	}
	std::vector<std::string> out;
	for (const auto &candidate : kCandidates) {
		const std::string cKey = Lower(candidate);
		if (cKey == key || !installedLower.contains(cKey) || existingLower.contains(cKey)) {
			continue;
		}
		out.push_back(candidate);
	}
	return out;
}

int main() {
	const std::set<std::string> installed = {
		"ebrima",
		"nirmala ui",
		"segoe ui historic",
		"sans serif collection",
		"segoe ui symbol",
		"cambria math",
	};

	// Open Sans keeps Vazirmatn UI NL first and appends missing rare-script fallbacks.
	const auto openSans = FilterFallbacksToAppend("Open Sans", installed, { "Vazirmatn UI NL" });
	assert((openSans == std::vector<std::string>{
		"Ebrima",
		"Nirmala UI",
		"Segoe UI Historic",
		"Sans Serif Collection",
		"Segoe UI Symbol",
		"Cambria Math",
	}));

	// Self-skip & deduplication when user already chose Segoe UI Historic or substitutes exist.
	const auto historic = FilterFallbacksToAppend("Segoe UI Historic", installed, { "Nirmala UI" });
	assert((historic == std::vector<std::string>{
		"Ebrima",
		"Sans Serif Collection",
		"Segoe UI Symbol",
		"Cambria Math",
	}));

	// Missing optional system fonts are skipped cleanly (e.g. older Windows without Sans Serif Collection).
	const std::set<std::string> win10 = { "ebrima", "nirmala ui", "segoe ui historic" };
	const auto legacy = FilterFallbacksToAppend("Segoe UI", win10, {});
	assert((legacy == std::vector<std::string>{
		"Ebrima",
		"Nirmala UI",
		"Segoe UI Historic",
	}));

	std::cout << "windows_unicode_fallback_regressions: logic ok\n";
	return 0;
}
''')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='luxury-unicode-fallback-') as directory:
        check(Path(directory))
    print('windows_unicode_fallback_regressions: ok')
