"""WebApp local HTTP CONNECT proxy & DPI bypass regression checks.

Compiles luxury/features/webapp_proxy/webapp_proxy_logic.{h,cpp} standalone with
-Wall -Wextra -Werror and tests:
- CONNECT target parsing (IPv4, [IPv6]:port, hostnames, CRLF/path injection rejection)
- HTTP absolute-URI forward request parsing & Proxy-Connection stripping
- TLS ClientHello detection & 2-byte split offset
- SOCKS5 greeting, RFC 1929 auth, and CONNECT builder
- HTTP proxy CONNECT request + Basic Auth & status line parsing
- Route precedence (SOCKS5 -> HTTP -> DirectDpiBypass -> DirectPlain; Mtproto/Web fall through)
- Safe WebView2 --proxy-server argument validation & Telegram edge fallback IPs
- Source wiring across lib_webview, 5 WebApp callers, Settings, and l10n.
"""
from pathlib import Path
import tempfile
from library_regressions import CXX, ROOT, STATIC, run, source, standalone

MAIN = r'''
#include "luxury/features/webapp_proxy/webapp_proxy_logic.cpp"

#include <cstdlib>
#include <iostream>
#include <vector>

using namespace Luxury::WebAppProxyLogic;

#define EXPECT(cond) do { if (!(cond)) { \
	std::cerr << "line " << __LINE__ << ": " #cond "\n"; std::abort(); } } while (0)

void TestRouting() {
	EXPECT(ChooseWebAppRoute(true, true, false, true) == Route::UpstreamSocks5);
	EXPECT(ChooseWebAppRoute(true, false, true, true) == Route::UpstreamHttp);
	// Mtproto / Web proxy enabled: proxyEnabled=true but isSocks5=false && isHttp=false.
	EXPECT(ChooseWebAppRoute(true, false, false, true) == Route::DirectDpiBypass);
	EXPECT(ChooseWebAppRoute(true, false, false, false) == Route::DirectPlain);
	EXPECT(ChooseWebAppRoute(false, true, false, true) == Route::DirectDpiBypass);
	EXPECT(ChooseWebAppRoute(false, false, true, false) == Route::DirectPlain);
}

void TestConnectParsing() {
	auto t = ParseHttpConnectTarget("CONNECT app.example.com:443 HTTP/1.1\r\nHost: app.example.com:443\r\n\r\n");
	EXPECT(t.valid && t.host == "app.example.com" && t.port == 443);

	t = ParseHttpConnectTarget("connect [2001:db8::1]:8443 HTTP/1.0\r\n\r\n");
	EXPECT(t.valid && t.host == "2001:db8::1" && t.port == 8443);

	EXPECT(!ParseHttpConnectTarget("CONNECT app.example.com:0 HTTP/1.1\r\n\r\n").valid);
	EXPECT(!ParseHttpConnectTarget("CONNECT app.example.com:70000 HTTP/1.1\r\n\r\n").valid);
	EXPECT(!ParseHttpConnectTarget("CONNECT bad/path:443 HTTP/1.1\r\n\r\n").valid);
	EXPECT(!ParseHttpConnectTarget("CONNECT bad@host:443 HTTP/1.1\r\n\r\n").valid);
	EXPECT(!ParseHttpConnectTarget("GET http://example.com/ HTTP/1.1\r\n\r\n").valid);
}

void TestHttpForwardParsing() {
	const auto req = ParseHttpForwardRequest(
		"GET http://example.com:8080/hello?x=1 HTTP/1.1\r\n"
		"Host: example.com:8080\r\n"
		"Proxy-Connection: keep-alive\r\n"
		"User-Agent: Test\r\n\r\n");
	EXPECT(req.valid && req.host == "example.com" && req.port == 8080);
	EXPECT(req.outboundHead.find("GET /hello?x=1 HTTP/1.1\r\n") == 0);
	EXPECT(req.outboundHead.find("Proxy-Connection") == std::string::npos);
	EXPECT(req.outboundHead.find("User-Agent: Test\r\n") != std::string::npos);
	EXPECT(req.outboundHead.ends_with("\r\n\r\n"));
}

void TestTlsSplit() {
	const uint8_t hello[] = { 0x16, 0x03, 0x01, 0x00, 0x50, 0x01, 0x00 };
	EXPECT(ShouldSplitTlsClientHello(hello));
	EXPECT(TlsClientHelloSplitOffset(hello) == 2);

	const uint8_t appData[] = { 0x17, 0x03, 0x03, 0x00, 0x10, 0x01 };
	EXPECT(!ShouldSplitTlsClientHello(appData));
	EXPECT(TlsClientHelloSplitOffset(appData) == 0);

	const uint8_t serverHello[] = { 0x16, 0x03, 0x03, 0x00, 0x20, 0x02 };
	EXPECT(!ShouldSplitTlsClientHello(serverHello));
	EXPECT(TlsClientHelloSplitOffset(serverHello) == 0);
}

void TestProxyBuilders() {
	EXPECT((BuildSocks5Greeting(false) == std::vector<uint8_t>{ 0x05, 0x01, 0x00 }));
	EXPECT((BuildSocks5Greeting(true) == std::vector<uint8_t>{ 0x05, 0x02, 0x00, 0x02 }));

	const auto auth = BuildSocks5UserPassAuth("u", "p");
	EXPECT((auth == std::vector<uint8_t>{ 0x01, 0x01, 'u', 0x01, 'p' }));

	const auto conn = BuildSocks5ConnectRequest("t.me", 443);
	EXPECT((conn == std::vector<uint8_t>{ 0x05, 0x01, 0x00, 0x03, 0x04, 't', '.', 'm', 'e', 0x01, 0xBB }));

	const auto httpReq = BuildHttpProxyConnectRequest("t.me", 443, "alice", "secret");
	EXPECT(httpReq.find("CONNECT t.me:443 HTTP/1.1\r\n") == 0);
	EXPECT(httpReq.find("Proxy-Authorization: Basic YWxpY2U6c2VjcmV0\r\n") != std::string::npos);

	EXPECT(ParseHttpProxyConnectStatus("HTTP/1.1 200 Connection Established\r\n\r\n") == 200);
	EXPECT(ParseHttpProxyConnectStatus("HTTP/1.1 407 Proxy Auth Required\r\n\r\n") == 407);
	EXPECT(ParseHttpProxyConnectStatus("HTTP/1.1 200 Partial") == 0);
	EXPECT(ParseHttpProxyConnectStatus("GARBAGE\r\n\r\n") == -1);
}

void TestSafetyAndFallback() {
	EXPECT(IsSafeProxyServerArg("http://127.0.0.1:54321"));
	EXPECT(!IsSafeProxyServerArg("http://127.0.0.1:54321 --evil"));
	EXPECT(!IsSafeProxyServerArg("http://127.0.0.1:0"));
	EXPECT(!IsSafeProxyServerArg("http://example.com:8080"));
	EXPECT(IsLoopbackHost("127.0.0.1"));
	EXPECT(IsLoopbackHost("localhost"));
	EXPECT(IsLoopbackHost("::1"));
	EXPECT(!IsLoopbackHost("t.me"));
	EXPECT(!TelegramBuiltinFallbackIp("t.me").empty());
	EXPECT(!TelegramBuiltinFallbackIp("web.telegram.org").empty());
	EXPECT(TelegramBuiltinFallbackIp("example.com").empty());
}

int main() {
	TestRouting();
	TestConnectParsing();
	TestHttpForwardParsing();
	TestTlsSplit();
	TestProxyBuilders();
	TestSafetyAndFallback();
	std::cout << "webapp_proxy logic ok\n";
	return 0;
}
'''


def check_sources():
	cmake = source('Telegram/CMakeLists.txt')
	for entry in (
		'luxury/features/webapp_proxy/webapp_proxy.cpp',
		'luxury/features/webapp_proxy/webapp_proxy.h',
		'luxury/features/webapp_proxy/webapp_proxy_logic.cpp',
		'luxury/features/webapp_proxy/webapp_proxy_logic.h',
	):
		assert entry in cmake, f'missing cmake entry: {entry}'

	for rel in (
		'Telegram/lib_webview/webview/webview_interface.h',
		'Telegram/lib_webview/webview/webview_embed.h',
		'Telegram/lib_webview/webview/webview_embed.cpp',
		'Telegram/lib_webview/webview/platform/win/webview_windows_edge_chromium.cpp',
		'Telegram/lib_webview/webview/platform/linux/webview_linux_webkitgtk.cpp',
	):
		text = source(rel)
		assert 'proxyServer' in text, f'proxyServer not wired in {rel}'

	for caller in (
		'Telegram/SourceFiles/ui/chat/attach/attach_bot_webview.cpp',
		'Telegram/SourceFiles/payments/ui/payments_panel.cpp',
		'Telegram/SourceFiles/iv/iv_controller.cpp',
		'Telegram/SourceFiles/iv/markdown/iv_markdown_embed_overlay.cpp',
		'Telegram/SourceFiles/ui/controls/location_picker.cpp',
	):
		text = source(caller)
		assert 'WebAppProxy::Instance().proxyServerUrl()' in text, f'missing proxy wiring in {caller}'

	app_cpp = source('Telegram/SourceFiles/core/application.cpp')
	assert 'WebAppProxy::Instance().shutdown()' in app_cpp

	proxy_cpp = source('Telegram/SourceFiles/luxury/features/webapp_proxy/webapp_proxy.cpp')
	assert 'ignoreSslErrors' not in proxy_cpp, 'TLS errors must never be ignored'
	assert 'QHostAddress::LocalHost' in proxy_cpp, 'proxy must bind localhost only'
	assert 'HTTP/1.1 403 Forbidden' in proxy_cpp, 'self-loop proxy requests must be rejected'

	settings_other = source('Telegram/SourceFiles/luxury/ui/settings/settings_other.cpp')
	assert 'luxury_WebAppProxyBypass' in settings_other

	print('webapp_proxy sources ok')


if __name__ == '__main__':
	with tempfile.TemporaryDirectory(prefix='webapp_proxy_') as d:
		tree = Path(d)
		(tree / 'luxury/features/webapp_proxy').mkdir(parents=True)
		for rel in (
			'luxury/features/webapp_proxy/webapp_proxy_logic.h',
			'luxury/features/webapp_proxy/webapp_proxy_logic.cpp',
		):
			(tree / rel).write_text(source('Telegram/SourceFiles/' + rel), encoding='utf-8', newline='\n')
		(tree / 'main.cpp').write_text(MAIN, encoding='utf-8', newline='\n')
		exe = tree / 'main.exe'
		run([CXX, '-std=c++20', '-O0', '-Wall', '-Wextra', '-Werror', '-I', str(tree), str(tree / 'main.cpp'), *STATIC, '-o', str(exe)], tree)
		standalone(exe)
		print(run([str(exe)], tree).strip())
	check_sources()
	print('webapp_proxy_regressions: ok')
