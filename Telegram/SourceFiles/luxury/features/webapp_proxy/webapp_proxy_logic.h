/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include <cstdint>
#include <span>
#include <string>
#include <string_view>
#include <vector>

namespace Luxury::WebAppProxyLogic {

inline constexpr size_t kMaxHttpHeaderBytes = 16 * 1024;

enum class Route {
	UpstreamSocks5,
	UpstreamHttp,
	DirectDpiBypass,
	DirectPlain,
};

struct ConnectTarget {
	std::string host;
	uint16_t port = 0;
	bool valid = false;
};

struct HttpForwardRequest {
	std::string host;
	uint16_t port = 0;
	std::string outboundHead;
	bool valid = false;
};

// Decides how the local WebApp proxy handles a connection. MTProto and Web
// proxies cannot carry arbitrary HTTPS traffic, so they fall through to direct
// or DPI-bypass routing.
[[nodiscard]] Route ChooseWebAppRoute(
	bool proxyEnabled,
	bool isSocks5,
	bool isHttp,
	bool bypassEnabled);

[[nodiscard]] ConnectTarget ParseHttpConnectTarget(std::string_view requestHead);
[[nodiscard]] HttpForwardRequest ParseHttpForwardRequest(
	std::string_view requestHead);

[[nodiscard]] bool ShouldSplitTlsClientHello(std::span<const uint8_t> data);
[[nodiscard]] size_t TlsClientHelloSplitOffset(std::span<const uint8_t> data);

[[nodiscard]] std::vector<uint8_t> BuildSocks5Greeting(bool hasAuth);
[[nodiscard]] std::vector<uint8_t> BuildSocks5UserPassAuth(
	std::string_view user,
	std::string_view pass);
[[nodiscard]] std::vector<uint8_t> BuildSocks5ConnectRequest(
	std::string_view host,
	uint16_t port);

[[nodiscard]] std::string BuildHttpProxyConnectRequest(
	std::string_view host,
	uint16_t port,
	std::string_view user,
	std::string_view pass);
// Returns HTTP status code (e.g. 200), 0 if incomplete, or -1 if invalid.
[[nodiscard]] int ParseHttpProxyConnectStatus(std::string_view responseHead);

[[nodiscard]] bool IsSafeProxyServerArg(std::string_view arg);
[[nodiscard]] bool IsLoopbackHost(std::string_view host);
[[nodiscard]] std::string_view TelegramBuiltinFallbackIp(std::string_view host);

} // namespace Luxury::WebAppProxyLogic
