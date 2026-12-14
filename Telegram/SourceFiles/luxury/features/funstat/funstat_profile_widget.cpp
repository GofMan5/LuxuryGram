/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/funstat/funstat_profile_widget.h"

#include "base/weak_ptr.h"
#include "data/data_peer.h"
#include "data/data_user.h"
#include "lang_auto.h"
#include "luxury/features/funstat/funstat_box.h"
#include "luxury/features/funstat/funstat_client.h"
#include "luxury/features/funstat/funstat_parser.h"
#include "luxury/features/funstat/funstat_types.h"
#include "luxury/luxury_settings.h"
#include "luxury/ui/settings/settings_funstat.h"
#include "luxury/utils/telegram_helpers.h"
#include "styles/style_basic.h"
#include "styles/style_layers.h"
#include "styles/style_luxury_styles.h"
#include "ui/effects/animations.h"
#include "ui/painter.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/labels.h"
#include "ui/wrap/slide_wrap.h"
#include "ui/wrap/vertical_layout.h"
#include "window/window_session_controller.h"

#include <QtCore/QDateTime>
#include <QtCore/QPointer>

#include <algorithm>
#include <memory>
#include <optional>
#include <vector>

namespace Luxury::FunStat {
namespace {

[[nodiscard]] QColor AlphaColor(const QColor &color, float64 alpha) {
	auto out = color;
	out.setAlphaF(std::clamp(alpha, 0., 1.));
	return out;
}

[[nodiscard]] QString FormatShortTimestamp(qint64 ms) {
	if (ms <= 0) {
		return QString();
	}
	return QDateTime::fromMSecsSinceEpoch(ms).toString(u"dd.MM HH:mm"_q);
}

[[nodiscard]] QString GroupTypeString(const ChatRef &chat) {
	if (chat.isChannel) {
		return tr::luxury_FunStatGroupTypeChannel(tr::now);
	}
	return chat.isPrivate
		? tr::luxury_FunStatGroupTypePrivate(tr::now)
		: tr::luxury_FunStatGroupTypePublic(tr::now);
}

struct CachedSectionsInfo {
	QString summaryText;
	qint64 latestFetchedAtMs = 0;
};

[[nodiscard]] CachedSectionsInfo CollectUserCachedInfo(int64_t userId) {
	auto &client = Client::Instance();
	QStringList parts;
	qint64 latestMs = 0;

	const auto record = [&](const QString &label, const auto &opt) {
		if (opt) {
			parts.push_back(label);
			latestMs = std::max<qint64>(latestMs, qint64(opt->meta.fetchedAtMs));
		}
	};

	const auto full = client.peekUserStatsFull(userId);
	const auto names = client.peekUserNames(userId);
	const auto usernames = client.peekUserUsernames(userId);
	const auto groups = client.peekUserGroups(userId);
	const auto stickers = client.peekUserStickers(userId);
	const auto common = client.peekUserCommonGroupsStat(userId);

	record(tr::luxury_FunStatTabOverview(tr::now), full);
	record(tr::luxury_FunStatTabNames(tr::now).split(u" ("_q).first(), names);
	record(u"@"_q, usernames);
	record(tr::luxury_FunStatGroupsLabel(tr::now), groups);
	record(tr::luxury_FunStatTabStickers(tr::now).split(u" ("_q).first(), stickers);
	record(tr::luxury_FunStatTabCommonGroups(tr::now).split(u" ("_q).first(), common);

	CachedSectionsInfo out;
	out.latestFetchedAtMs = latestMs;
	if (!parts.isEmpty()) {
		out.summaryText = parts.join(u", "_q);
	}
	return out;
}

class PillTag final : public Ui::RpWidget {
public:
	explicit PillTag(QWidget *parent)
	: RpWidget(parent) {
		setAttribute(Qt::WA_TransparentForMouseEvents);
	}

	void setBadge(const QString &text, bool danger) {
		const auto changed = (_text != text) || (_danger != danger);
		_text = text;
		_danger = danger;
		setVisible(!text.isEmpty());
		updateNaturalSize();
		if (changed) {
			update();
		}
	}

	[[nodiscard]] int naturalHeight() const {
		return st::luxuryFunStatChipFont->height
			+ st::luxuryFunStatBadgePadding.top()
			+ st::luxuryFunStatBadgePadding.bottom();
	}

	[[nodiscard]] int naturalWidthForText(int maxWidth) const {
		if (_text.isEmpty()) {
			return 0;
		}
		const auto pad = st::luxuryFunStatBadgePadding.left()
			+ st::luxuryFunStatBadgePadding.right();
		const auto ideal = st::luxuryFunStatChipFont->width(_text) + pad;
		return (maxWidth > 0) ? std::min(ideal, maxWidth) : ideal;
	}

protected:
	void paintEvent(QPaintEvent *e) override {
		if (_text.isEmpty()) {
			return;
		}
		auto p = Painter(this);
		auto hq = PainterHighQualityEnabler(p);
		const auto accent = _danger
			? st::attentionButtonFg->c
			: st::windowActiveTextFg->c;
		const auto inset = st::luxuryFunStatCardBorderWidth / 2.;
		const auto plate = QRectF(
			inset,
			inset,
			width() - st::luxuryFunStatCardBorderWidth,
			height() - st::luxuryFunStatCardBorderWidth);
		p.setPen(QPen(AlphaColor(accent, 0.38), st::luxuryFunStatCardBorderWidth));
		p.setBrush(AlphaColor(accent, 0.14));
		p.drawRoundedRect(
			plate,
			st::luxuryFunStatBadgeRadius,
			st::luxuryFunStatBadgeRadius);

		p.setFont(st::luxuryFunStatChipFont);
		p.setPen(accent);
		const auto innerW = std::max(
			0,
			width()
				- st::luxuryFunStatBadgePadding.left()
				- st::luxuryFunStatBadgePadding.right());
		const auto elided = st::luxuryFunStatChipFont->elided(_text, innerW);
		p.drawText(rect(), Qt::AlignCenter, elided);
	}

private:
	void updateNaturalSize() {
		if (_text.isEmpty()) {
			resize(0, 0);
			return;
		}
		resize(naturalWidthForText(0), naturalHeight());
	}

	QString _text;
	bool _danger = false;

};

struct ProfileCardState {
	std::optional<UserStatsMin> min;
	std::optional<UserReputation> rep;
	std::optional<GroupInfo> groupInfo;
	std::optional<std::vector<GroupMemberEntry>> groupMembers;
	qint64 minFetchedAtMs = 0;
	qint64 groupInfoFetchedAtMs = 0;
	qint64 groupMembersFetchedAtMs = 0;
	QString cachedUserSummary;
	qint64 cachedUserLatestMs = 0;
	BalanceSnapshot balance;
	QString errorText;
	bool loading = false;
	bool authError = false;
	bool loadedOnce = false;
	int64_t peerId = 0;
};

class ProfileSummaryCard final : public Ui::AbstractButton {
public:
	ProfileSummaryCard(QWidget *parent, bool isUser)
	: AbstractButton(parent)
	, _isUser(isUser) {
		_layout = Ui::CreateChild<Ui::VerticalLayout>(this);

		_header = _layout->add(object_ptr<Ui::RpWidget>(_layout));
		_header->setAttribute(Qt::WA_TransparentForMouseEvents);

		_titleLabel = Ui::CreateChild<Ui::FlatLabel>(
			_header,
			rpl::single(u"FunStat"_q),
			st::luxuryFunStatTitleLabel);
		_titleLabel->setAttribute(Qt::WA_TransparentForMouseEvents);

		_badgePill = Ui::CreateChild<PillTag>(_header);
		_badgePill->setVisible(false);

		_actionLabel = Ui::CreateChild<Ui::FlatLabel>(
			_header,
			isUser ? tr::luxury_FunStatProfileDetails() : tr::luxury_FunStatGroupOpen(),
			st::luxuryFunStatActionLabel);
		_actionLabel->setAttribute(Qt::WA_TransparentForMouseEvents);

		_line1 = _layout->add(
			object_ptr<Ui::FlatLabel>(
				_layout,
				isUser
					? tr::luxury_FunStatLoading()
					: tr::luxury_FunStatGroupSubtitle(),
				st::luxuryFunStatMetaLabel));
		_line1->setAttribute(Qt::WA_TransparentForMouseEvents);

		_line2 = _layout->add(
			object_ptr<Ui::FlatLabel>(
				_layout,
				rpl::single(QString()),
				st::luxuryFunStatMetaLabel),
			style::margins(0, st::luxuryFunStatCardRowSkip, 0, 0));
		_line2->setAttribute(Qt::WA_TransparentForMouseEvents);
		_line2->setVisible(false);

		_line3 = _layout->add(
			object_ptr<Ui::FlatLabel>(
				_layout,
				rpl::single(QString()),
				st::luxuryFunStatMetaLabel),
			style::margins(0, st::luxuryFunStatCardRowSkip, 0, 0));
		_line3->setAttribute(Qt::WA_TransparentForMouseEvents);
		_line3->setVisible(false);
	}

	void applyState(const ProfileCardState &state) {
		auto badgeText = QString();
		auto badgeDanger = false;

		if (_isUser) {
			if (state.rep
				&& (!state.rep->reputationName.empty() || state.rep->numVotes > 0)) {
				const auto &r = *state.rep;
				badgeText = r.reputationName.empty()
					? QString::number(r.bayesianAverage, 'f', 1)
					: u"%1 • %2"_q
						.arg(QString::fromStdString(r.reputationName))
						.arg(QString::number(r.bayesianAverage, 'f', 1));
				const auto code = QString::fromStdString(r.reputationCode).toUpper();
				badgeDanger = code.contains(u"NEGATIVE"_q);
			} else if (state.cachedUserLatestMs > 0) {
				badgeText = tr::luxury_FunStatCachedAt(
					tr::now,
					lt_date,
					FormatShortTimestamp(state.cachedUserLatestMs));
			}
			_badgePill->setBadge(badgeText, badgeDanger);

			_actionLabel->setText(state.authError
				? tr::luxury_FunStatTapForSettings(tr::now)
				: tr::luxury_FunStatProfileDetails(tr::now));

			auto l2 = QString();
			auto l3Parts = QStringList();

			if (state.authError) {
				_line1->setText(tr::luxury_FunStatErrorAuth(tr::now));
				l2 = tr::luxury_FunStatTapForSettings(tr::now);
			} else if (state.loading && !state.min) {
				_line1->setText(tr::luxury_FunStatLoading(tr::now));
			} else if (state.min) {
				const auto &m = *state.min;
				const auto msgStr = QString::fromStdString(FormatCount(m.totalMsgCount));
				const auto grpStr = QString::fromStdString(FormatCount(m.totalGroups));
				const auto admStr = QString::fromStdString(FormatCount(m.admInGroups));
				auto line1Text = tr::luxury_FunStatProfileLine1(
					tr::now,
					lt_messages,
					msgStr,
					lt_groups,
					grpStr,
					lt_admins,
					admStr);
				if (m.isBot) {
					line1Text += u" • "_q + tr::luxury_FunStatStatusBot(tr::now);
				} else if (!m.isActive) {
					line1Text += u" • "_q + tr::luxury_FunStatStatusInactive(tr::now);
				}
				_line1->setText(line1Text);

				const auto first = m.firstMsgDate.empty()
					? u"—"_q
					: QString::fromStdString(FormatIsoDate(m.firstMsgDate));
				const auto last = m.lastMsgDate.empty()
					? u"—"_q
					: QString::fromStdString(FormatIsoDate(m.lastMsgDate));
				l2 = tr::luxury_FunStatProfileLine2(
					tr::now,
					lt_first,
					first,
					lt_last,
					last,
					lt_names,
					QString::fromStdString(FormatCount(m.namesCount)),
					lt_usernames,
					QString::fromStdString(FormatCount(m.usernamesCount)));
				if (state.rep && state.rep->numVotes > 0) {
					l2 += u" • +%1/−%2"_q
						.arg(QString::fromStdString(FormatCount(state.rep->positiveCount)))
						.arg(QString::fromStdString(FormatCount(state.rep->negativeCount)));
				}
			} else if (!state.errorText.isEmpty()) {
				_line1->setText(tr::luxury_FunStatErrorGeneric(tr::now));
				l2 = state.errorText;
			} else {
				_line1->setText(tr::luxury_FunStatNoSummary(tr::now));
			}

			if (!state.cachedUserSummary.isEmpty()) {
				l3Parts.push_back(u"%1: %2 (%3)"_q
					.arg(tr::luxury_FunStatCachedSections(tr::now))
					.arg(state.cachedUserSummary)
					.arg(FormatShortTimestamp(state.cachedUserLatestMs)));
			} else if (state.minFetchedAtMs > 0) {
				l3Parts.push_back(tr::luxury_FunStatLoadedAt(
					tr::now,
					lt_date,
					FormatShortTimestamp(state.minFetchedAtMs)));
			}
			if (state.balance.amount) {
				l3Parts.push_back(tr::luxury_FunStatBalanceValue(
					tr::now,
					lt_amount,
					QString::number(*state.balance.amount, 'f', 2)));
			}

			_line2->setText(l2);
			_hasLine2 = !l2.isEmpty();

			const auto l3 = l3Parts.join(u" • "_q);
			_line3->setText(l3);
			_hasLine3 = !l3.isEmpty();
		} else {
			const auto latestGroupMs = std::max(
				state.groupInfoFetchedAtMs,
				state.groupMembersFetchedAtMs);
			if (latestGroupMs > 0) {
				badgeText = tr::luxury_FunStatCachedAt(
					tr::now,
					lt_date,
					FormatShortTimestamp(latestGroupMs));
			}
			_badgePill->setBadge(badgeText, false);
			_actionLabel->setText(tr::luxury_FunStatGroupOpen(tr::now));

			auto l1 = QString();
			auto l2Parts = QStringList();
			auto l3Parts = QStringList();

			if (state.groupInfo) {
				const auto &g = *state.groupInfo;
				auto titleParts = QStringList();
				if (!g.chat.title.empty()) {
					titleParts.push_back(QString::fromStdString(g.chat.title));
				}
				if (!g.chat.username.empty()) {
					titleParts.push_back(u"@"_q + QString::fromStdString(g.chat.username));
				}
				titleParts.push_back(GroupTypeString(g.chat));
				if (g.membersCount) {
					titleParts.push_back(u"%1: %2"_q
						.arg(tr::luxury_FunStatMembersCountLabel(tr::now))
						.arg(QString::fromStdString(FormatCount(*g.membersCount))));
				}
				if (g.todayMessagesCount) {
					titleParts.push_back(u"%1: %2"_q
						.arg(tr::luxury_FunStatMessagesLabel(tr::now))
						.arg(QString::fromStdString(FormatCount(*g.todayMessagesCount))));
				}
				l1 = titleParts.join(u" • "_q);
				if (state.groupInfoFetchedAtMs > 0) {
					l2Parts.push_back(tr::luxury_FunStatCachedAt(
						tr::now,
						lt_date,
						FormatShortTimestamp(state.groupInfoFetchedAtMs)));
				}
			} else {
				l1 = tr::luxury_FunStatGroupSubtitle(tr::now);
			}

			if (state.groupMembers) {
				l2Parts.push_back(u"%1: %2 (%3)"_q
					.arg(tr::luxury_FunStatMembersCountLabel(tr::now))
					.arg(QString::fromStdString(FormatCount(int64_t(state.groupMembers->size()))))
					.arg(FormatShortTimestamp(state.groupMembersFetchedAtMs)));
			}

			l3Parts.push_back(u"ID: %1"_q.arg(state.peerId));
			if (state.balance.amount) {
				l3Parts.push_back(tr::luxury_FunStatBalanceValue(
					tr::now,
					lt_amount,
					QString::number(*state.balance.amount, 'f', 2)));
			}

			_line1->setText(l1);
			const auto l2 = l2Parts.join(u" • "_q);
			_line2->setText(l2);
			_hasLine2 = !l2.isEmpty();

			const auto l3 = l3Parts.join(u" • "_q);
			_line3->setText(l3);
			_hasLine3 = !l3.isEmpty();
		}

		if (width() > 0) {
			resize(width(), layoutGeometry(width()));
		}
	}

protected:
	int resizeGetHeight(int newWidth) override {
		return layoutGeometry(newWidth);
	}

	void onStateChanged(State was, StateChangeSource source) override {
		AbstractButton::onStateChanged(was, source);
		update();
	}

	void paintEvent(QPaintEvent *e) override {
		auto p = Painter(this);
		PainterHighQualityEnabler hq(p);
		const auto r = rect();
		const auto bg = anim::color(
			st::windowBg,
			st::windowBgOver,
			isOver() ? 0.92 : 0.48);
		p.setPen(QPen(st::shadowFg, st::luxuryFunStatCardBorderWidth));
		p.setBrush(bg);
		p.drawRoundedRect(
			r.adjusted(0, 0, -1, -1),
			st::luxuryFunStatCardRadius,
			st::luxuryFunStatCardRadius);
	}

private:
	int layoutGeometry(int w) {
		if (w <= 0) {
			return height();
		}
		const auto &pad = st::luxuryFunStatCardInnerPadding;
		const auto innerW = std::max(1, w - pad.left() - pad.right());

		_titleLabel->resizeToNaturalWidth(innerW);
		_actionLabel->resizeToNaturalWidth(innerW);

		const auto pillH = !_badgePill->isHidden() ? _badgePill->naturalHeight() : 0;
		const auto rowH = std::max({
			_titleLabel->height(),
			_actionLabel->height(),
			pillH,
		});
		const auto headerH = rowH + st::luxuryFunStatCardRowSkip;
		_header->resize(innerW, headerH);
		_titleLabel->moveToLeft(0, (rowH - _titleLabel->height()) / 2, innerW);
		_actionLabel->moveToRight(0, (rowH - _actionLabel->height()) / 2, innerW);

		const auto badgeLeft = _titleLabel->width() + st::luxuryFunStatCardSectionSkip;
		const auto badgeRightLimit = innerW - _actionLabel->width() - st::luxuryFunStatCardSectionSkip;
		const auto availableBadgeW = badgeRightLimit - badgeLeft;
		if (availableBadgeW > st::luxuryFunStatCardSectionSkip && _badgePill->naturalWidthForText(0) > 0) {
			const auto wBadge = _badgePill->naturalWidthForText(availableBadgeW);
			_badgePill->resize(wBadge, _badgePill->naturalHeight());
			_badgePill->moveToLeft(badgeLeft, (rowH - _badgePill->height()) / 2, innerW);
			_badgePill->setVisible(true);
		} else {
			_badgePill->setVisible(false);
		}

		if (_line2) {
			_line2->setVisible(_hasLine2);
		}
		if (_line3) {
			_line3->setVisible(_hasLine3);
		}

		_layout->resizeToWidth(innerW);
		_layout->moveToLeft(pad.left(), pad.top());
		return pad.top() + _layout->height() + pad.bottom();
	}

	bool _isUser = false;
	bool _hasLine2 = false;
	bool _hasLine3 = false;
	Ui::VerticalLayout *_layout = nullptr;
	Ui::RpWidget *_header = nullptr;
	Ui::FlatLabel *_titleLabel = nullptr;
	PillTag *_badgePill = nullptr;
	Ui::FlatLabel *_actionLabel = nullptr;
	Ui::FlatLabel *_line1 = nullptr;
	Ui::FlatLabel *_line2 = nullptr;
	Ui::FlatLabel *_line3 = nullptr;
};

} // namespace

not_null<Ui::SlideWrap<Ui::VerticalLayout>*> AddProfileSection(
		not_null<Ui::VerticalLayout*> container,
		not_null<Window::SessionController*> controller,
		not_null<PeerData*> peer) {
	const auto wrap = container->add(
		object_ptr<Ui::SlideWrap<Ui::VerticalLayout>>(
			container,
			object_ptr<Ui::VerticalLayout>(container)));
	const auto inner = wrap->entity();
	const auto user = peer->asUser();
	const auto card = inner->add(
		object_ptr<ProfileSummaryCard>(inner, user != nullptr),
		st::luxuryFunStatCardOuterMargin,
		style::al_justify);

	auto state = std::make_shared<ProfileCardState>();
	state->peerId = int64_t(getBareID(peer));
	state->balance = Client::Instance().balanceSnapshot();

	const auto cardWeak = QPointer<ProfileSummaryCard>(card);
	const auto syncCacheToState = [=] {
		auto &client = Client::Instance();
		state->balance = client.balanceSnapshot();
		if (user) {
			if (const auto cachedMin = client.peekUserStatsMin(state->peerId)) {
				state->min = cachedMin->data;
				state->minFetchedAtMs = qint64(cachedMin->meta.fetchedAtMs);
			} else if (const auto cachedFull = client.peekUserStatsFull(state->peerId)) {
				if (!state->min) {
					state->min = cachedFull->data.min;
					state->minFetchedAtMs = qint64(cachedFull->meta.fetchedAtMs);
				}
			}
			if (const auto cachedRep = client.peekUserReputation(state->peerId)) {
				state->rep = cachedRep->data;
			}
			const auto info = CollectUserCachedInfo(state->peerId);
			state->cachedUserSummary = info.summaryText;
			state->cachedUserLatestMs = info.latestFetchedAtMs;
		} else {
			if (const auto cachedInfo = client.peekGroupInfo(state->peerId)) {
				state->groupInfo = cachedInfo->data;
				state->groupInfoFetchedAtMs = qint64(cachedInfo->meta.fetchedAtMs);
			} else {
				state->groupInfo = std::nullopt;
				state->groupInfoFetchedAtMs = 0;
			}
			if (const auto cachedMembers = client.peekGroupMembers(state->peerId)) {
				state->groupMembers = cachedMembers->data;
				state->groupMembersFetchedAtMs = qint64(cachedMembers->meta.fetchedAtMs);
			} else {
				state->groupMembers = std::nullopt;
				state->groupMembersFetchedAtMs = 0;
			}
		}
		if (cardWeak) {
			cardWeak->applyState(*state);
		}
	};

	const auto startUserFetch = [=] {
		if (!user || state->loadedOnce || !LuxurySettings::getInstance().isFunStatActive()) {
			return;
		}
		state->loadedOnce = true;
		state->authError = false;
		state->errorText.clear();
		syncCacheToState();

		const auto hasCachedMin = state->min.has_value();
		const auto hasCachedRep = state->rep.has_value();
		if (hasCachedMin && hasCachedRep) {
			state->loading = false;
			if (cardWeak) {
				cardWeak->applyState(*state);
			}
			return;
		}

		state->loading = !hasCachedMin;
		if (cardWeak) {
			cardWeak->applyState(*state);
		}

		if (!hasCachedMin) {
			Client::Instance().fetchUserStatsMin(
				state->peerId,
				[=](ApiResult<UserStatsMin> res) {
					state->loading = false;
					if (res.httpStatus == 401 || res.httpStatus == 403) {
						state->authError = true;
						state->errorText.clear();
					} else if (res.ok) {
						state->min = std::move(res.data);
						state->minFetchedAtMs = qint64(res.meta.fetchedAtMs);
						state->errorText.clear();
					} else if (res.httpStatus != 404 && !res.meta.errorMessage.empty()) {
						state->errorText = QString::fromStdString(res.meta.errorMessage);
					} else {
						state->errorText.clear();
					}
					if (cardWeak) {
						cardWeak->applyState(*state);
					}
				});
		}
		if (!hasCachedRep) {
			Client::Instance().fetchUserReputation(
				state->peerId,
				[=](ApiResult<UserReputation> res) {
					if (res.httpStatus == 401 || res.httpStatus == 403) {
						state->authError = true;
					} else if (res.ok) {
						state->rep = std::move(res.data);
					}
					if (cardWeak) {
						cardWeak->applyState(*state);
					}
				});
		}
	};

	const auto controllerWeak = base::make_weak(controller);
	card->setClickedCallback([=] {
		const auto strong = controllerWeak.get();
		if (!strong) {
			return;
		}
		if (state->authError) {
			strong->showSettings(Settings::LuxuryFunStat::Id());
		} else if (user) {
			ShowUserBox(strong, user, state->min, state->rep);
		} else {
			ShowGroupBox(strong, peer);
		}
	});

	const auto resetAndFetch = [=] {
		state->loadedOnce = false;
		state->min = std::nullopt;
		state->rep = std::nullopt;
		state->groupInfo = std::nullopt;
		state->groupMembers = std::nullopt;
		state->minFetchedAtMs = 0;
		state->groupInfoFetchedAtMs = 0;
		state->groupMembersFetchedAtMs = 0;
		state->cachedUserSummary.clear();
		state->cachedUserLatestMs = 0;
		state->authError = false;
		state->errorText.clear();
		state->loading = false;
		syncCacheToState();
		if (LuxurySettings::getInstance().isFunStatActive()) {
			startUserFetch();
		}
	};

	LuxurySettings::getInstance().funStatActiveValue(
	) | rpl::on_next([=](bool active) {
		wrap->toggle(active, anim::type::instant);
		if (active) {
			syncCacheToState();
			startUserFetch();
		}
	}, wrap->lifetime());

	LuxurySettings::getInstance().funStatBaseUrlValue(
	) | rpl::skip(1) | rpl::on_next([=](const QString &) {
		resetAndFetch();
	}, wrap->lifetime());

	LuxurySettings::getInstance().funStatApiKeyChanges(
	) | rpl::on_next([=](const QString &) {
		resetAndFetch();
	}, wrap->lifetime());

	Client::Instance().cacheChanges(
	) | rpl::on_next([=] {
		if (LuxurySettings::getInstance().isFunStatActive()) {
			syncCacheToState();
		}
	}, card->lifetime());

	Client::Instance().balanceSnapshotValue(
	) | rpl::on_next([=](const BalanceSnapshot &bal) {
		state->balance = bal;
		if (cardWeak && LuxurySettings::getInstance().isFunStatActive()) {
			cardWeak->applyState(*state);
		}
	}, card->lifetime());

	wrap->finishAnimating();
	return wrap;
}

} // namespace Luxury::FunStat
