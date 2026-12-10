/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/webapp_proxy/webapp_proxy.h"

#include "base/basic_types.h"
#include "base/debug_log.h"
#include "core/application.h"
#include "core/core_settings.h"
#include "luxury/features/webapp_proxy/webapp_proxy_logic.h"
#include "luxury/luxury_settings.h"
#include "mtproto/mtproto_proxy_data.h"

#include <QtCore/QByteArray>
#include <QtCore/QDateTime>
#include <QtCore/QJsonArray>
#include <QtCore/QJsonDocument>
#include <QtCore/QJsonObject>
#include <QtCore/QPointer>
#include <QtCore/QTimer>
#include <QtCore/QUrl>
#include <QtCore/QUrlQuery>
#include <QtNetwork/QHostInfo>
#include <QtNetwork/QNetworkAccessManager>
#include <QtNetwork/QNetworkProxy>
#include <QtNetwork/QNetworkReply>
#include <QtNetwork/QNetworkRequest>
#include <QtNetwork/QTcpServer>
#include <QtNetwork/QTcpSocket>

#include <algorithm>
#include <span>
#include <utility>

namespace Luxury {
namespace {

constexpr auto kMaxSessions = 128;
constexpr auto kConnectTimeoutMs = 15000;
constexpr auto kIdleTimeoutMs = 120000;
constexpr auto kDohTimeoutMs = 4000;
constexpr auto kClientHelloSplitDelayMs = 1;
constexpr auto kMinDnsTtlSec = 30;
constexpr auto kMaxDnsTtlSec = 300;
constexpr auto kMaxDnsCacheEntries = 512;

[[nodiscard]] qint64 NowMs() {
	return QDateTime::currentMSecsSinceEpoch();
}

} // namespace

class WebAppProxy::TunnelSession final : public QObject {
public:
	TunnelSession(
		not_null<WebAppProxy*> owner,
		QTcpSocket *client);
	~TunnelSession() override;

	void detachOwner() {
		_owner = nullptr;
	}

private:
	enum class State {
		ReadingRequest,
		ResolvingDns,
		ConnectingDirect,
		Socks5Greeting,
		Socks5Auth,
		Socks5Connect,
		HttpProxyConnect,
		Tunneling,
		Closing,
	};

	void onClientReadyRead();
	void onClientDisconnected();
	void onUpstreamConnected();
	void onUpstreamReadyRead();
	void onUpstreamDisconnected();
	void onTimeout();
	void touchIdle();
	void failAndClose(const char *httpError = nullptr);
	void startDirectConnect();
	void tryNextAddress();
	void beginTunnel();
	void forwardClientBytes(const QByteArray &chunk);
	void flushSplitTail();

	WebAppProxy *_owner = nullptr;
	QTcpSocket *_client = nullptr;
	QTcpSocket *_upstream = nullptr;
	QTimer _timeoutTimer;
	State _state = State::ReadingRequest;
	WebAppProxyLogic::Route _route = WebAppProxyLogic::Route::DirectPlain;

	QByteArray _clientBuffer;
	QByteArray _upstreamBuffer;
	QByteArray _pendingFirstBody;
	QByteArray _pendingSplitTail;

	QString _targetHost;
	quint16 _targetPort = 0;
	bool _isConnect = false;
	bool _firstClientChunkDone = false;
	bool _waitingSplitFlush = false;

	QString _proxyHost;
	quint16 _proxyPort = 0;
	QString _proxyUser;
	QString _proxyPassword;

	QVector<QHostAddress> _addresses;
	int _addressIndex = 0;
};

WebAppProxy::TunnelSession::TunnelSession(
	not_null<WebAppProxy*> owner,
	QTcpSocket *client)
: QObject(owner)
, _owner(owner)
, _client(client) {
	_owner->_sessions.emplace(this);
	_client->setParent(this);
	_client->setSocketOption(QAbstractSocket::LowDelayOption, 1);

	_timeoutTimer.setSingleShot(true);
	connect(&_timeoutTimer, &QTimer::timeout, this, [=] { onTimeout(); });
	_timeoutTimer.start(kConnectTimeoutMs);

	connect(_client, &QTcpSocket::readyRead, this, [=] { onClientReadyRead(); });
	connect(_client, &QTcpSocket::disconnected, this, [=] { onClientDisconnected(); });
	connect(_client, &QAbstractSocket::errorOccurred, this, [=] { failAndClose(); });

	if (_client->bytesAvailable() > 0) {
		onClientReadyRead();
	}
}

WebAppProxy::TunnelSession::~TunnelSession() {
	if (_owner) {
		_owner->_sessions.remove(this);
	}
}

void WebAppProxy::TunnelSession::touchIdle() {
	if (_state == State::Tunneling) {
		_timeoutTimer.start(kIdleTimeoutMs);
	} else {
		_timeoutTimer.start(kConnectTimeoutMs);
	}
}

void WebAppProxy::TunnelSession::onTimeout() {
	failAndClose((_state == State::Tunneling) ? nullptr : "HTTP/1.1 504 Gateway Timeout\r\n\r\n");
}

void WebAppProxy::TunnelSession::failAndClose(const char *httpError) {
	if (_state == State::Closing) {
		return;
	}
	_state = State::Closing;
	_timeoutTimer.stop();
	if (httpError && _client && _client->state() == QAbstractSocket::ConnectedState) {
		_client->write(httpError);
		_client->flush();
	}
	if (_upstream) {
		_upstream->abort();
	}
	if (_client) {
		_client->disconnectFromHost();
		if (_client->state() != QAbstractSocket::UnconnectedState) {
			_client->abort();
		}
	}
	deleteLater();
}

void WebAppProxy::TunnelSession::onClientDisconnected() {
	failAndClose();
}

void WebAppProxy::TunnelSession::onUpstreamDisconnected() {
	if (_client && _client->bytesToWrite() > 0) {
		// Let remaining buffered bytes drain to the client before closing.
		_upstream->deleteLater();
		_upstream = nullptr;
		if (_state == State::Tunneling) {
			_timeoutTimer.start(2000);
			connect(_client, &QIODevice::bytesWritten, this, [=] {
				if (_client && _client->bytesToWrite() == 0) {
					failAndClose();
				}
			});
			return;
		}
	}
	failAndClose();
}

void WebAppProxy::TunnelSession::onClientReadyRead() {
	if (_state == State::Closing) {
		return;
	}
	if (_state == State::Tunneling) {
		const auto chunk = _client->readAll();
		if (!chunk.isEmpty()) {
			touchIdle();
			forwardClientBytes(chunk);
		}
		return;
	}
	if (_state != State::ReadingRequest) {
		return;
	}
	_clientBuffer.append(_client->readAll());
	if (_clientBuffer.size() > qsizetype(WebAppProxyLogic::kMaxHttpHeaderBytes)) {
		failAndClose("HTTP/1.1 431 Request Header Fields Too Large\r\n\r\n");
		return;
	}
	const auto headEnd = _clientBuffer.indexOf("\r\n\r\n");
	if (headEnd < 0) {
		return;
	}
	const auto totalHeadLen = headEnd + 4;
	const auto headView = std::string_view(
		_clientBuffer.constData(),
		size_t(totalHeadLen));

	const auto connectTarget = WebAppProxyLogic::ParseHttpConnectTarget(headView);
	if (connectTarget.valid) {
		_isConnect = true;
		_targetHost = QString::fromStdString(connectTarget.host);
		_targetPort = connectTarget.port;
		_pendingFirstBody = _clientBuffer.mid(totalHeadLen);
		_clientBuffer.clear();
	} else {
		const auto forward = WebAppProxyLogic::ParseHttpForwardRequest(headView);
		if (!forward.valid) {
			failAndClose("HTTP/1.1 400 Bad Request\r\n\r\n");
			return;
		}
		_isConnect = false;
		_targetHost = QString::fromStdString(forward.host);
		_targetPort = forward.port;
		// Preserve full body after headers for downstream forwarding.
		const auto restBody = _clientBuffer.mid(totalHeadLen);
		_pendingFirstBody = QByteArray(
			forward.outboundHead.data(),
			qsizetype(forward.outboundHead.size()));
		_pendingFirstBody.append(restBody);
		_clientBuffer.clear();
	}

	const auto &proxySettings = Core::App().settings().proxy();
	const auto selected = proxySettings.selected();
	const auto proxyEnabled = proxySettings.isEnabled();
	const auto isSocks5 = (selected.type == MTP::ProxyData::Type::Socks5);
	const auto isHttp = (selected.type == MTP::ProxyData::Type::Http);
	const auto bypassEnabled = LuxurySettings::getInstance().webAppProxyBypass();

	QHostAddress literalCheck;
	const auto isLoopback = WebAppProxyLogic::IsLoopbackHost(
		_targetHost.toStdString())
		|| (literalCheck.setAddress(_targetHost) && literalCheck.isLoopback());
	if (isLoopback && _owner && _targetPort == _owner->_port) {
		failAndClose("HTTP/1.1 403 Forbidden\r\n\r\n");
		return;
	}

	_route = isLoopback
		? WebAppProxyLogic::Route::DirectPlain
		: WebAppProxyLogic::ChooseWebAppRoute(
			proxyEnabled,
			isSocks5,
			isHttp,
			bypassEnabled);

	if (_route == WebAppProxyLogic::Route::UpstreamSocks5
		|| _route == WebAppProxyLogic::Route::UpstreamHttp) {
		_proxyHost = selected.host;
		_proxyPort = quint16(selected.port);
		_proxyUser = selected.user;
		_proxyPassword = selected.password;
		if (_proxyHost.isEmpty() || _proxyPort == 0) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		_upstream = new QTcpSocket(this);
		_upstream->setProxy(QNetworkProxy(QNetworkProxy::NoProxy));
		_upstream->setSocketOption(QAbstractSocket::LowDelayOption, 1);
		connect(_upstream, &QTcpSocket::connected, this, [=] { onUpstreamConnected(); });
		connect(_upstream, &QTcpSocket::readyRead, this, [=] { onUpstreamReadyRead(); });
		connect(_upstream, &QTcpSocket::disconnected, this, [=] { onUpstreamDisconnected(); });
		connect(_upstream, &QAbstractSocket::errorOccurred, this, [=] {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
		});
		_state = (_route == WebAppProxyLogic::Route::UpstreamSocks5)
			? State::Socks5Greeting
			: State::HttpProxyConnect;
		_upstream->connectToHost(_proxyHost, _proxyPort);
		return;
	}

	// Direct or DirectDpiBypass.
	if (_route == WebAppProxyLogic::Route::DirectDpiBypass) {
		_state = State::ResolvingDns;
		const auto weak = QPointer<TunnelSession>(this);
		_owner->resolveHost(_targetHost, [=](QVector<QHostAddress> addrs) {
			if (!weak || _state != State::ResolvingDns) {
				return;
			}
			_addresses = std::move(addrs);
			startDirectConnect();
		});
	} else {
		_state = State::ResolvingDns;
		QHostInfo::lookupHost(_targetHost, this, [=](const QHostInfo &info) {
			if (_state != State::ResolvingDns) {
				return;
			}
			for (const auto &addr : info.addresses()) {
				_addresses.push_back(addr);
			}
			startDirectConnect();
		});
	}
}

void WebAppProxy::TunnelSession::startDirectConnect() {
	if (_addresses.isEmpty()) {
		failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
		return;
	}
	_addressIndex = 0;
	_state = State::ConnectingDirect;
	tryNextAddress();
}

void WebAppProxy::TunnelSession::tryNextAddress() {
	if (_state != State::ConnectingDirect) {
		return;
	}
	if (_addressIndex >= _addresses.size()) {
		failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
		return;
	}
	if (_upstream) {
		_upstream->disconnect(this);
		_upstream->abort();
		_upstream->deleteLater();
		_upstream = nullptr;
	}
	_upstream = new QTcpSocket(this);
	_upstream->setProxy(QNetworkProxy(QNetworkProxy::NoProxy));
	_upstream->setSocketOption(QAbstractSocket::LowDelayOption, 1);
	connect(_upstream, &QTcpSocket::connected, this, [=] { onUpstreamConnected(); });
	connect(_upstream, &QTcpSocket::readyRead, this, [=] { onUpstreamReadyRead(); });
	connect(_upstream, &QTcpSocket::disconnected, this, [=] { onUpstreamDisconnected(); });
	connect(_upstream, &QAbstractSocket::errorOccurred, this, [=] {
		if (_state == State::ConnectingDirect) {
			++_addressIndex;
			tryNextAddress();
		} else {
			failAndClose();
		}
	});
	const auto addr = _addresses[_addressIndex];
	_upstream->connectToHost(addr, _targetPort);
}

void WebAppProxy::TunnelSession::onUpstreamConnected() {
	touchIdle();
	switch (_state) {
	case State::ConnectingDirect:
		beginTunnel();
		break;
	case State::Socks5Greeting: {
		const auto hasAuth = !_proxyUser.isEmpty() || !_proxyPassword.isEmpty();
		const auto greeting = WebAppProxyLogic::BuildSocks5Greeting(hasAuth);
		_upstream->write(
			reinterpret_cast<const char*>(greeting.data()),
			qsizetype(greeting.size()));
	} break;
	case State::HttpProxyConnect: {
		const auto req = WebAppProxyLogic::BuildHttpProxyConnectRequest(
			_targetHost.toStdString(),
			_targetPort,
			_proxyUser.toStdString(),
			_proxyPassword.toStdString());
		if (req.empty()) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		_upstream->write(req.data(), qsizetype(req.size()));
	} break;
	default:
		break;
	}
}

void WebAppProxy::TunnelSession::onUpstreamReadyRead() {
	if (_state == State::Closing || !_upstream) {
		return;
	}
	if (_state == State::Tunneling) {
		const auto data = _upstream->readAll();
		if (!data.isEmpty() && _client) {
			touchIdle();
			_client->write(data);
		}
		return;
	}
	_upstreamBuffer.append(_upstream->readAll());
	if (_state == State::HttpProxyConnect) {
		const auto status = WebAppProxyLogic::ParseHttpProxyConnectStatus(
			std::string_view(_upstreamBuffer.constData(), size_t(_upstreamBuffer.size())));
		if (status == 0) {
			if (_upstreamBuffer.size() > qsizetype(WebAppProxyLogic::kMaxHttpHeaderBytes)) {
				failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			}
			return;
		}
		const auto headEnd = _upstreamBuffer.indexOf("\r\n\r\n");
		const auto extra = _upstreamBuffer.mid(headEnd + 4);
		_upstreamBuffer.clear();
		if (status < 200 || status >= 300) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		beginTunnel();
		if (!extra.isEmpty() && _client) {
			_client->write(extra);
		}
		return;
	}
	if (_state == State::Socks5Greeting) {
		if (_upstreamBuffer.size() < 2) {
			return;
		}
		const auto ver = uint8_t(_upstreamBuffer[0]);
		const auto method = uint8_t(_upstreamBuffer[1]);
		_upstreamBuffer.remove(0, 2);
		if (ver != 0x05 || method == 0xFF) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		if (method == 0x02) {
			const auto auth = WebAppProxyLogic::BuildSocks5UserPassAuth(
				_proxyUser.toUtf8().toStdString(),
				_proxyPassword.toUtf8().toStdString());
			if (auth.empty()) {
				failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
				return;
			}
			_state = State::Socks5Auth;
			_upstream->write(
				reinterpret_cast<const char*>(auth.data()),
				qsizetype(auth.size()));
			return;
		} else if (method != 0x00) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		const auto req = WebAppProxyLogic::BuildSocks5ConnectRequest(
			_targetHost.toUtf8().toStdString(),
			_targetPort);
		if (req.empty()) {
			failAndClose("HTTP/1.1 400 Bad Request\r\n\r\n");
			return;
		}
		_state = State::Socks5Connect;
		_upstream->write(
			reinterpret_cast<const char*>(req.data()),
			qsizetype(req.size()));
		if (!_upstreamBuffer.isEmpty()) {
			onUpstreamReadyRead();
		}
		return;
	}
	if (_state == State::Socks5Auth) {
		if (_upstreamBuffer.size() < 2) {
			return;
		}
		const auto status = uint8_t(_upstreamBuffer[1]);
		_upstreamBuffer.remove(0, 2);
		if (status != 0x00) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		const auto req = WebAppProxyLogic::BuildSocks5ConnectRequest(
			_targetHost.toUtf8().toStdString(),
			_targetPort);
		if (req.empty()) {
			failAndClose("HTTP/1.1 400 Bad Request\r\n\r\n");
			return;
		}
		_state = State::Socks5Connect;
		_upstream->write(
			reinterpret_cast<const char*>(req.data()),
			qsizetype(req.size()));
		if (!_upstreamBuffer.isEmpty()) {
			onUpstreamReadyRead();
		}
		return;
	}
	if (_state == State::Socks5Connect) {
		if (_upstreamBuffer.size() < 4) {
			return;
		}
		const auto ver = uint8_t(_upstreamBuffer[0]);
		const auto rep = uint8_t(_upstreamBuffer[1]);
		const auto atyp = uint8_t(_upstreamBuffer[3]);
		auto needed = qsizetype(0);
		if (atyp == 0x01) {
			needed = 10;
		} else if (atyp == 0x04) {
			needed = 22;
		} else if (atyp == 0x03) {
			if (_upstreamBuffer.size() < 5) {
				return;
			}
			needed = 7 + uint8_t(_upstreamBuffer[4]);
		} else {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		if (_upstreamBuffer.size() < needed) {
			return;
		}
		const auto extra = _upstreamBuffer.mid(needed);
		_upstreamBuffer.clear();
		if (ver != 0x05 || rep != 0x00) {
			failAndClose("HTTP/1.1 502 Bad Gateway\r\n\r\n");
			return;
		}
		beginTunnel();
		if (!extra.isEmpty() && _client) {
			_client->write(extra);
		}
	}
}

void WebAppProxy::TunnelSession::beginTunnel() {
	_state = State::Tunneling;
	touchIdle();
	if (_isConnect) {
		_client->write("HTTP/1.1 200 Connection Established\r\n\r\n");
		_client->flush();
	}
	if (!_pendingFirstBody.isEmpty()) {
		const auto body = std::exchange(_pendingFirstBody, QByteArray());
		forwardClientBytes(body);
	}
	if (_client && _client->bytesAvailable() > 0) {
		const auto more = _client->readAll();
		if (!more.isEmpty()) {
			forwardClientBytes(more);
		}
	}
}

void WebAppProxy::TunnelSession::forwardClientBytes(const QByteArray &chunk) {
	if (!_upstream || chunk.isEmpty()) {
		return;
	}
	if (_waitingSplitFlush) {
		_pendingSplitTail.append(chunk);
		return;
	}
	if (!_firstClientChunkDone) {
		_firstClientChunkDone = true;
		if (_route == WebAppProxyLogic::Route::DirectDpiBypass) {
			const auto span = std::span<const uint8_t>(
				reinterpret_cast<const uint8_t*>(chunk.constData()),
				size_t(chunk.size()));
			const auto splitAt = WebAppProxyLogic::TlsClientHelloSplitOffset(span);
			if (splitAt > 0 && splitAt < size_t(chunk.size())) {
				_waitingSplitFlush = true;
				_upstream->write(chunk.constData(), qint64(splitAt));
				_upstream->flush();
				_pendingSplitTail = chunk.mid(qsizetype(splitAt));
				QTimer::singleShot(kClientHelloSplitDelayMs, this, [=] {
					flushSplitTail();
				});
				return;
			}
		}
	}
	_upstream->write(chunk);
}

void WebAppProxy::TunnelSession::flushSplitTail() {
	_waitingSplitFlush = false;
	if (_state != State::Tunneling || !_upstream) {
		_pendingSplitTail.clear();
		return;
	}
	if (!_pendingSplitTail.isEmpty()) {
		const auto tail = std::exchange(_pendingSplitTail, QByteArray());
		_upstream->write(tail);
		_upstream->flush();
	}
}

WebAppProxy::WebAppProxy() = default;

WebAppProxy::~WebAppProxy() {
	shutdown();
	for (auto *session : _sessions) {
		session->detachOwner();
	}
	_sessions.clear();
}

WebAppProxy &WebAppProxy::Instance() {
	static WebAppProxy instance;
	return instance;
}

void WebAppProxy::ensureStarted() {
	if (_server && _server->isListening()) {
		return;
	}
	_server = std::make_unique<QTcpServer>();
	_server->setProxy(QNetworkProxy(QNetworkProxy::NoProxy));
	if (!_server->listen(QHostAddress::LocalHost, 0)) {
		LOG(("WebAppProxy Error: failed to listen on 127.0.0.1: %1")
			.arg(_server->errorString()));
		_server.reset();
		_port = 0;
		return;
	}
	_port = _server->serverPort();
	connect(_server.get(), &QTcpServer::newConnection, this, [=] {
		handleIncomingConnection();
	});
	LOG(("WebAppProxy Info: listening on 127.0.0.1:%1").arg(_port));
}

QString WebAppProxy::proxyServerUrl() {
	ensureStarted();
	return _port
		? u"http://127.0.0.1:%1"_q.arg(_port)
		: QString();
}

void WebAppProxy::shutdown() {
	if (_server) {
		_server->close();
		_server.reset();
	}
	_port = 0;
	const auto sessions = _sessions;
	for (auto *session : sessions) {
		session->deleteLater();
	}
	_dohNam.reset();
}

void WebAppProxy::handleIncomingConnection() {
	while (_server && _server->hasPendingConnections()) {
		auto *socket = _server->nextPendingConnection();
		if (!socket) {
			continue;
		}
		if (int(_sessions.size()) >= kMaxSessions) {
			socket->abort();
			socket->deleteLater();
			continue;
		}
		new TunnelSession(this, socket);
	}
}

void WebAppProxy::resolveHost(
		const QString &host,
		std::function<void(QVector<QHostAddress>)> callback) {
	QHostAddress literal;
	if (literal.setAddress(host)) {
		callback({ literal });
		return;
	}
	const auto key = host.toLower();
	const auto now = NowMs();
	if (const auto it = _dnsCache.find(key); it != _dnsCache.end()) {
		if (it->second.expiresAtMs > now && !it->second.addresses.isEmpty()) {
			callback(it->second.addresses);
			return;
		}
	}
	startDohLookup(key, 0, std::move(callback));
}

void WebAppProxy::startDohLookup(
		const QString &host,
		int providerIndex,
		std::function<void(QVector<QHostAddress>)> callback) {
	static constexpr const char *kDohProviders[] = {
		"https://1.1.1.1/dns-query",
		"https://8.8.8.8/resolve",
	};
	if (providerIndex >= int(std::size(kDohProviders))) {
		QHostInfo::lookupHost(host, this, [=](const QHostInfo &info) {
			auto result = info.addresses();
			if (result.isEmpty()) {
				const auto fallback = WebAppProxyLogic::TelegramBuiltinFallbackIp(
					host.toStdString());
				if (!fallback.empty()) {
					QHostAddress addr;
					if (addr.setAddress(QString::fromLatin1(
							fallback.data(),
							qsizetype(fallback.size())))) {
						result.push_back(addr);
					}
				}
			}
			callback(std::move(result));
		});
		return;
	}

	if (!_dohNam) {
		_dohNam = std::make_unique<QNetworkAccessManager>();
		_dohNam->setProxy(QNetworkProxy(QNetworkProxy::NoProxy));
	}

	auto url = QUrl(QString::fromLatin1(kDohProviders[providerIndex]));
	auto query = QUrlQuery();
	query.addQueryItem(u"name"_q, host);
	query.addQueryItem(u"type"_q, u"A"_q);
	url.setQuery(query);

	QNetworkRequest req(url);
	req.setRawHeader("Accept", "application/dns-json");
	req.setTransferTimeout(kDohTimeoutMs);

	auto *reply = _dohNam->get(req);
	const auto weak = QPointer<WebAppProxy>(this);
	connect(reply, &QNetworkReply::finished, this, [
		weak,
		reply,
		host,
		providerIndex,
		callback = std::move(callback)
	]() mutable {
		reply->deleteLater();
		if (!weak) {
			return;
		}
		auto addresses = QVector<QHostAddress>();
		auto minTtl = kMaxDnsTtlSec;
		if (reply->error() == QNetworkReply::NoError) {
			const auto doc = QJsonDocument::fromJson(reply->readAll());
			const auto answers = doc.object().value(u"Answer"_q).toArray();
			for (const auto &val : answers) {
				const auto obj = val.toObject();
				if (obj.value(u"type"_q).toInt() != 1) {
					continue;
				}
				QHostAddress addr;
				if (addr.setAddress(obj.value(u"data"_q).toString())) {
					addresses.push_back(addr);
					const auto ttl = obj.value(u"TTL"_q).toInt(kMinDnsTtlSec);
					minTtl = std::clamp(ttl, kMinDnsTtlSec, minTtl);
				}
			}
		}
		if (!addresses.isEmpty()) {
			if (weak->_dnsCache.size() >= kMaxDnsCacheEntries) {
				weak->_dnsCache.clear();
			}
			weak->_dnsCache[host] = DnsCacheEntry{
				.addresses = addresses,
				.expiresAtMs = NowMs() + qint64(minTtl) * 1000,
			};
			callback(std::move(addresses));
			return;
		}
		weak->startDohLookup(host, providerIndex + 1, std::move(callback));
	});
}

} // namespace Luxury
