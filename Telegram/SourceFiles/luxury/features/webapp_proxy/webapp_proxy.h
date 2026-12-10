/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#pragma once

#include "base/flat_set.h"

#include <QtCore/QObject>
#include <QtCore/QString>
#include <QtCore/QVector>
#include <QtNetwork/QHostAddress>

#include <functional>
#include <map>
#include <memory>

class QNetworkAccessManager;
class QTcpServer;
class QTcpSocket;

namespace Luxury {

// In-process local HTTP CONNECT proxy bound to 127.0.0.1:<ephemeral> for
// WebView-based WebApps. Keeps one constant localhost port per process so
// WebView2 never hits ERROR_INVALID_STATE from changing browser arguments,
// while dynamically routing each new connection through Telegram's SOCKS5/HTTP
// proxy or built-in DPI bypass (DoH + TLS ClientHello split + QUIC disabled).
class WebAppProxy final : public QObject {
public:
	[[nodiscard]] static WebAppProxy &Instance();

	// Lazily starts the localhost proxy server and returns "http://127.0.0.1:<port>".
	// Returns an empty string if listening on 127.0.0.1 fails.
	[[nodiscard]] QString proxyServerUrl();

	void shutdown();

	struct DnsCacheEntry {
		QVector<QHostAddress> addresses;
		qint64 expiresAtMs = 0;
	};

	void resolveHost(
		const QString &host,
		std::function<void(QVector<QHostAddress>)> callback);

	WebAppProxy(const WebAppProxy &) = delete;
	WebAppProxy &operator=(const WebAppProxy &) = delete;

private:
	WebAppProxy();
	~WebAppProxy() override;

	class TunnelSession;
	void ensureStarted();
	void handleIncomingConnection();
	void startDohLookup(
		const QString &host,
		int providerIndex,
		std::function<void(QVector<QHostAddress>)> callback);

	std::unique_ptr<QTcpServer> _server;
	std::unique_ptr<QNetworkAccessManager> _dohNam;
	std::map<QString, DnsCacheEntry> _dnsCache;
	base::flat_set<TunnelSession*> _sessions;
	quint16 _port = 0;

};

} // namespace Luxury
