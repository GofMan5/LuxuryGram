/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/webapp_proxy/webapp_proxy_logic.h"

#include <algorithm>
#include <array>

namespace Luxury::WebAppProxyLogic {
namespace {

[[nodiscard]] char Lower(char ch) {
	return (ch >= 'A' && ch <= 'Z') ? char(ch - 'A' + 'a') : ch;
}

[[nodiscard]] bool EqualNoCase(std::string_view a, std::string_view b) {
	if (a.size() != b.size()) {
		return false;
	}
	for (size_t i = 0; i != a.size(); ++i) {
		if (Lower(a[i]) != Lower(b[i])) {
			return false;
		}
	}
	return true;
}

[[nodiscard]] bool StartsWithNoCase(std::string_view text, std::string_view prefix) {
	return (text.size() >= prefix.size())
		&& EqualNoCase(text.substr(0, prefix.size()), prefix);
}

[[nodiscard]] bool HasControlOrSpace(std::string_view value) {
	for (const auto ch : value) {
		const auto u = static_cast<unsigned char>(ch);
		if (u <= 0x20 || u == 0x7F) {
			return true;
		}
	}
	return false;
}

[[nodiscard]] bool ParsePort(std::string_view text, uint16_t &out) {
	if (text.empty() || text.size() > 5) {
		return false;
	}
	uint32_t value = 0;
	for (const auto ch : text) {
		if (ch < '0' || ch > '9') {
			return false;
		}
		value = value * 10 + uint32_t(ch - '0');
	}
	if (value == 0 || value > 65535) {
		return false;
	}
	out = uint16_t(value);
	return true;
}

[[nodiscard]] bool IsValidHost(std::string_view host) {
	if (host.empty() || host.size() > 255 || HasControlOrSpace(host)) {
		return false;
	}
	for (const auto ch : host) {
		if (ch == '/' || ch == '\\' || ch == '@' || ch == '?' || ch == '#') {
			return false;
		}
	}
	return true;
}

[[nodiscard]] bool ParseHostPort(
		std::string_view authority,
		uint16_t defaultPort,
		std::string &outHost,
		uint16_t &outPort) {
	if (authority.empty() || HasControlOrSpace(authority)) {
		return false;
	}
	if (authority.front() == '[') {
		const auto close = authority.find(']');
		if (close == std::string_view::npos || close <= 1) {
			return false;
		}
		const auto host = authority.substr(1, close - 1);
		if (!IsValidHost(host) || host.find(':') == std::string_view::npos) {
			return false;
		}
		const auto rest = authority.substr(close + 1);
		if (rest.empty()) {
			if (defaultPort == 0) {
				return false;
			}
			outHost = std::string(host);
			outPort = defaultPort;
			return true;
		}
		if (rest.front() != ':') {
			return false;
		}
		if (!ParsePort(rest.substr(1), outPort)) {
			return false;
		}
		outHost = std::string(host);
		return true;
	}
	const auto colon = authority.rfind(':');
	if (colon == std::string_view::npos) {
		if (defaultPort == 0 || !IsValidHost(authority)) {
			return false;
		}
		outHost = std::string(authority);
		outPort = defaultPort;
		return true;
	}
	const auto host = authority.substr(0, colon);
	if (!IsValidHost(host) || host.find(':') != std::string_view::npos) {
		return false;
	}
	if (!ParsePort(authority.substr(colon + 1), outPort)) {
		return false;
	}
	outHost = std::string(host);
	return true;
}

[[nodiscard]] std::string Base64Encode(std::string_view input) {
	static constexpr std::string_view kAlphabet
		= "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
	auto out = std::string();
	out.reserve(((input.size() + 2) / 3) * 4);
	for (size_t i = 0; i < input.size(); i += 3) {
		const auto b0 = static_cast<unsigned char>(input[i]);
		const auto has1 = (i + 1 < input.size());
		const auto has2 = (i + 2 < input.size());
		const auto b1 = has1 ? static_cast<unsigned char>(input[i + 1]) : 0U;
		const auto b2 = has2 ? static_cast<unsigned char>(input[i + 2]) : 0U;
		out.push_back(kAlphabet[(b0 >> 2) & 0x3F]);
		out.push_back(kAlphabet[((b0 & 0x03) << 4) | (b1 >> 4)]);
		out.push_back(has1 ? kAlphabet[((b1 & 0x0F) << 2) | (b2 >> 6)] : '=');
		out.push_back(has2 ? kAlphabet[b2 & 0x3F] : '=');
	}
	return out;
}

[[nodiscard]] std::string LowerCopy(std::string_view value) {
	auto out = std::string(value);
	for (auto &ch : out) {
		ch = Lower(ch);
	}
	return out;
}

} // namespace

Route ChooseWebAppRoute(
		bool proxyEnabled,
		bool isSocks5,
		bool isHttp,
		bool bypassEnabled) {
	if (proxyEnabled && isSocks5) {
		return Route::UpstreamSocks5;
	} else if (proxyEnabled && isHttp) {
		return Route::UpstreamHttp;
	}
	return bypassEnabled ? Route::DirectDpiBypass : Route::DirectPlain;
}

ConnectTarget ParseHttpConnectTarget(std::string_view requestHead) {
	const auto lineEnd = requestHead.find("\r\n");
	const auto firstLine = (lineEnd == std::string_view::npos)
		? requestHead
		: requestHead.substr(0, lineEnd);
	const auto sp1 = firstLine.find(' ');
	if (sp1 == std::string_view::npos) {
		return {};
	}
	const auto method = firstLine.substr(0, sp1);
	if (!EqualNoCase(method, "CONNECT")) {
		return {};
	}
	const auto rest = firstLine.substr(sp1 + 1);
	const auto sp2 = rest.find(' ');
	if (sp2 == std::string_view::npos || sp2 == 0) {
		return {};
	}
	const auto authority = rest.substr(0, sp2);
	const auto version = rest.substr(sp2 + 1);
	if (!version.starts_with("HTTP/1.")) {
		return {};
	}
	auto result = ConnectTarget();
	if (!ParseHostPort(authority, 0, result.host, result.port)) {
		return {};
	}
	result.valid = true;
	return result;
}

HttpForwardRequest ParseHttpForwardRequest(std::string_view requestHead) {
	const auto end = requestHead.find("\r\n\r\n");
	if (end == std::string_view::npos) {
		return {};
	}
	const auto lineEnd = requestHead.find("\r\n");
	const auto firstLine = requestHead.substr(0, lineEnd);
	const auto sp1 = firstLine.find(' ');
	if (sp1 == std::string_view::npos || sp1 == 0) {
		return {};
	}
	const auto method = firstLine.substr(0, sp1);
	if (EqualNoCase(method, "CONNECT") || HasControlOrSpace(method)) {
		return {};
	}
	const auto rest = firstLine.substr(sp1 + 1);
	const auto sp2 = rest.find(' ');
	if (sp2 == std::string_view::npos || sp2 == 0) {
		return {};
	}
	const auto uri = rest.substr(0, sp2);
	const auto version = rest.substr(sp2 + 1);
	if (!version.starts_with("HTTP/1.") || !StartsWithNoCase(uri, "http://")) {
		return {};
	}
	const auto afterScheme = uri.substr(7);
	const auto slash = afterScheme.find('/');
	const auto authority = (slash == std::string_view::npos)
		? afterScheme
		: afterScheme.substr(0, slash);
	const auto path = (slash == std::string_view::npos)
		? std::string_view("/")
		: afterScheme.substr(slash);

	auto result = HttpForwardRequest();
	if (!ParseHostPort(authority, 80, result.host, result.port)) {
		return {};
	}
	result.outboundHead.append(method).append(" ").append(path).append(" ")
		.append(version).append("\r\n");

	auto headers = requestHead.substr(lineEnd + 2, end - (lineEnd + 2));
	while (!headers.empty()) {
		const auto next = headers.find("\r\n");
		const auto line = (next == std::string_view::npos)
			? headers
			: headers.substr(0, next);
		if (next == std::string_view::npos) {
			headers = {};
		} else {
			headers.remove_prefix(next + 2);
		}
		if (line.empty()) {
			continue;
		}
		if (StartsWithNoCase(line, "Proxy-Connection:")
			|| StartsWithNoCase(line, "Proxy-Authorization:")) {
			continue;
		}
		result.outboundHead.append(line).append("\r\n");
	}
	result.outboundHead.append("\r\n");
	result.valid = true;
	return result;
}

bool ShouldSplitTlsClientHello(std::span<const uint8_t> data) {
	return (data.size() >= 6)
		&& (data[0] == 0x16)
		&& (data[1] == 0x03)
		&& (data[5] == 0x01);
}

size_t TlsClientHelloSplitOffset(std::span<const uint8_t> data) {
	return ShouldSplitTlsClientHello(data) ? size_t(2) : size_t(0);
}

std::vector<uint8_t> BuildSocks5Greeting(bool hasAuth) {
	if (hasAuth) {
		return { 0x05, 0x02, 0x00, 0x02 };
	}
	return { 0x05, 0x01, 0x00 };
}

std::vector<uint8_t> BuildSocks5UserPassAuth(
		std::string_view user,
		std::string_view pass) {
	if (user.size() > 255 || pass.size() > 255) {
		return {};
	}
	auto result = std::vector<uint8_t>();
	result.reserve(3 + user.size() + pass.size());
	result.push_back(0x01);
	result.push_back(uint8_t(user.size()));
	result.insert(result.end(), user.begin(), user.end());
	result.push_back(uint8_t(pass.size()));
	result.insert(result.end(), pass.begin(), pass.end());
	return result;
}

std::vector<uint8_t> BuildSocks5ConnectRequest(
		std::string_view host,
		uint16_t port) {
	if (host.empty() || host.size() > 255 || port == 0) {
		return {};
	}
	auto result = std::vector<uint8_t>();
	result.reserve(7 + host.size());
	result.push_back(0x05);
	result.push_back(0x01); // CONNECT
	result.push_back(0x00); // RSV
	result.push_back(0x03); // DOMAINNAME
	result.push_back(uint8_t(host.size()));
	result.insert(result.end(), host.begin(), host.end());
	result.push_back(uint8_t((port >> 8) & 0xFF));
	result.push_back(uint8_t(port & 0xFF));
	return result;
}

std::string BuildHttpProxyConnectRequest(
		std::string_view host,
		uint16_t port,
		std::string_view user,
		std::string_view pass) {
	if (!IsValidHost(host) || port == 0) {
		return {};
	}
	const auto formattedHost = (host.find(':') != std::string_view::npos)
		? ("[" + std::string(host) + "]")
		: std::string(host);
	const auto authority = formattedHost + ":" + std::to_string(port);
	auto out = std::string();
	out.append("CONNECT ").append(authority).append(" HTTP/1.1\r\n");
	out.append("Host: ").append(authority).append("\r\n");
	if (!user.empty() || !pass.empty()) {
		const auto creds = std::string(user) + ":" + std::string(pass);
		out.append("Proxy-Authorization: Basic ")
			.append(Base64Encode(creds))
			.append("\r\n");
	}
	out.append("Proxy-Connection: Keep-Alive\r\n\r\n");
	return out;
}

int ParseHttpProxyConnectStatus(std::string_view responseHead) {
	const auto end = responseHead.find("\r\n\r\n");
	if (end == std::string_view::npos) {
		return 0;
	}
	const auto lineEnd = responseHead.find("\r\n");
	const auto statusLine = responseHead.substr(0, lineEnd);
	if (!statusLine.starts_with("HTTP/1.")) {
		return -1;
	}
	const auto sp = statusLine.find(' ');
	if (sp == std::string_view::npos || sp + 4 > statusLine.size()) {
		return -1;
	}
	int code = 0;
	for (size_t i = 0; i != 3; ++i) {
		const auto ch = statusLine[sp + 1 + i];
		if (ch < '0' || ch > '9') {
			return -1;
		}
		code = code * 10 + (ch - '0');
	}
	return (code >= 100 && code <= 599) ? code : -1;
}

bool IsSafeProxyServerArg(std::string_view arg) {
	static constexpr std::string_view kPrefix = "http://127.0.0.1:";
	if (!arg.starts_with(kPrefix) || HasControlOrSpace(arg)) {
		return false;
	}
	for (const auto ch : arg) {
		if (ch == '"' || ch == '\'' || ch == ';' || ch == '&' || ch == '|') {
			return false;
		}
	}
	uint16_t port = 0;
	return ParsePort(arg.substr(kPrefix.size()), port);
}

bool IsLoopbackHost(std::string_view host) {
	const auto lower = LowerCopy(host);
	if (lower == "localhost"
		|| lower.ends_with(".localhost")
		|| lower == "::1"
		|| lower == "[::1]"
		|| lower == "127.0.0.1") {
		return true;
	}
	return lower.starts_with("127.");
}

std::string_view TelegramBuiltinFallbackIp(std::string_view host) {
	const auto lower = LowerCopy(host);
	if (lower == "t.me" || lower.ends_with(".t.me") || lower == "telegram.me") {
		return "149.154.167.99";
	} else if (lower == "web.telegram.org" || lower.ends_with(".web.telegram.org")) {
		return "149.154.167.220";
	} else if (lower == "telegram.org" || lower.ends_with(".telegram.org")) {
		return "149.154.167.99";
	}
	return {};
}

} // namespace Luxury::WebAppProxyLogic
