/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/funstat/funstat_box.h"

#include "base/weak_ptr.h"
#include "data/data_peer.h"
#include "data/data_user.h"
#include "lang_auto.h"
#include "luxury/features/funstat/funstat_client.h"
#include "luxury/features/funstat/funstat_parser.h"
#include "luxury/ui/settings/settings_funstat.h"
#include "luxury/utils/telegram_helpers.h"
#include "styles/style_boxes.h"
#include "styles/style_layers.h"
#include "styles/style_luxury_styles.h"
#include "styles/style_widgets.h"
#include "ui/effects/animations.h"
#include "ui/layers/generic_box.h"
#include "ui/painter.h"
#include "ui/text/text_utilities.h"
#include "ui/ui_utility.h"
#include "ui/vertical_list.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/fields/input_field.h"
#include "ui/widgets/labels.h"
#include "ui/wrap/vertical_layout.h"
#include "window/window_session_controller.h"

#include <QtCore/QPointer>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>

#include <algorithm>
#include <array>
#include <memory>

namespace Luxury::FunStat {
namespace {

constexpr auto kDefaultPageSize = 20;
constexpr auto kMaxChannelBotIdOffset = int64_t(1000000000000LL);
constexpr auto kTabsPerRow = 4;

[[nodiscard]] int64_t PeerBotApiId(not_null<PeerData*> peer) {
	const auto bare = int64_t(getBareID(peer));
	if (peer->isChannel()) {
		return -(kMaxChannelBotIdOffset + bare);
	} else if (peer->isChat()) {
		return -bare;
	}
	return bare;
}

[[nodiscard]] QString QStr(const std::string &s) {
	return QString::fromStdString(s);
}

[[nodiscard]] QString FmtCount(int64_t v) {
	return QString::fromStdString(FormatCount(v));
}

[[nodiscard]] QString FmtDate(const std::string &iso) {
	return iso.empty()
		? u"—"_q
		: QString::fromStdString(FormatIsoDate(iso));
}

[[nodiscard]] QString FmtPercent(double v) {
	return u"%1%"_q.arg(v, 0, 'f', 1);
}

[[nodiscard]] QString FmtError(const ApiMeta &meta, int httpStatus) {
	if (httpStatus == 401 || httpStatus == 403) {
		return tr::luxury_FunStatErrorAuth(tr::now);
	}
	if (!meta.errorMessage.empty()) {
		return QStr(meta.errorMessage);
	}
	return tr::luxury_FunStatErrorGeneric(tr::now);
}

class CardButton final : public Ui::AbstractButton {
public:
	CardButton(
		QWidget *parent,
		const QString &primary,
		const QString &secondary,
		const QString &trailing = QString())
	: AbstractButton(parent) {
		const auto layout = Ui::CreateChild<Ui::VerticalLayout>(this);
		const auto top = layout->add(
			object_ptr<Ui::FlatLabel>(
				layout,
				rpl::single(primary),
				st::luxuryFunStatTitleLabel));
		top->setAttribute(Qt::WA_TransparentForMouseEvents);
		if (!secondary.isEmpty()) {
			const auto sub = layout->add(
				object_ptr<Ui::FlatLabel>(
					layout,
					rpl::single(secondary),
					st::luxuryFunStatMetaLabel));
			sub->setAttribute(Qt::WA_TransparentForMouseEvents);
		}
		if (!trailing.isEmpty()) {
			const auto meta = layout->add(
				object_ptr<Ui::FlatLabel>(
					layout,
					rpl::single(trailing),
					st::luxuryFunStatMetaLabel));
			meta->setAttribute(Qt::WA_TransparentForMouseEvents);
		}
		widthValue() | rpl::on_next([=](int w) {
			const auto &pad = st::luxuryFunStatRowPadding;
			const auto innerW = std::max(1, w - pad.left() - pad.right());
			layout->resizeToWidth(innerW);
			layout->moveToLeft(pad.left(), pad.top());
			resize(w, pad.top() + layout->height() + pad.bottom());
		}, lifetime());
	}

protected:
	void onStateChanged(State was, StateChangeSource source) override {
		AbstractButton::onStateChanged(was, source);
		update();
	}

	void paintEvent(QPaintEvent *e) override {
		auto p = QPainter(this);
		PainterHighQualityEnabler hq(p);
		const auto r = rect();
		const auto bg = anim::color(
			st::windowBg,
			st::windowBgOver,
			isOver() ? 0.9 : 0.45);
		p.setPen(QPen(st::shadowFg, st::luxuryFunStatCardBorderWidth));
		p.setBrush(bg);
		p.drawRoundedRect(
			r.adjusted(0, 0, -1, -1),
			st::luxuryFunStatRowRadius,
			st::luxuryFunStatRowRadius);
	}
};

void AddCopyCard(
		not_null<Ui::GenericBox*> box,
		not_null<Ui::VerticalLayout*> container,
		const QString &primary,
		const QString &secondary,
		const QString &copyValue,
		const QString &trailing = QString()) {
	const auto btn = container->add(
		object_ptr<CardButton>(container, primary, secondary, trailing),
		st::luxuryFunStatRowMargin);
	const auto boxWeak = QPointer<Ui::GenericBox>(box);
	btn->setClickedCallback([=] {
		if (!copyValue.isEmpty() && boxWeak) {
			QGuiApplication::clipboard()->setText(copyValue);
			boxWeak->showToast(tr::lng_text_copied(tr::now));
		}
	});
}

void AddKeyValueLine(
		not_null<Ui::VerticalLayout*> container,
		const QString &label,
		const QString &value) {
	if (value.isEmpty()) {
		return;
	}
	container->add(
		object_ptr<Ui::FlatLabel>(
			container,
			rpl::single(Ui::Text::Bold(label + u": "_q).append(value)),
			st::luxuryFunStatBodyLabel),
		st::luxuryFunStatRowMargin);
}

void UpdateBalanceLabel(
		not_null<Ui::FlatLabel*> label,
		std::optional<double> balance) {
	if (!balance) {
		label->setText(tr::luxury_FunStatBalanceUnknown(tr::now));
	} else {
		label->setText(tr::luxury_FunStatBalanceValue(
			tr::now,
			lt_amount,
			QString::number(*balance, 'f', 2)));
	}
}

enum class UserTab {
	Overview,
	Names,
	Usernames,
	Groups,
	Messages,
	Gifts,
	Stickers,
	CommonGroups,
};

struct UserBoxState {
	int64_t userId = 0;
	UserTab tab = UserTab::Overview;
	std::optional<UserStatsMin> min;
	std::optional<UserReputation> rep;
	std::optional<UserStatsFull> full;
	std::optional<std::vector<HistoryEntry>> names;
	std::optional<std::vector<HistoryEntry>> usernames;
	std::optional<UsernameUsageInfo> lastUsernameUsage;
	QString lastCheckedUsername;
	std::optional<std::vector<UserGroupEntry>> groups;
	std::optional<PagedMessages> messages;
	std::optional<std::vector<GiftRelationEntry>> gifts;
	std::optional<std::vector<StickerPackEntry>> stickers;
	std::optional<std::vector<CommonGroupStatEntry>> commonGroups;
	QString msgQuery;
	int msgPage = 1;
	int giftsPage = 1;
	QString error;
	bool loading = false;
	QPointer<Ui::VerticalLayout> tabBarHost;
	QPointer<Ui::RpWidget> tabGrid;
	QPointer<Ui::VerticalLayout> contentHost;
	QPointer<Ui::VerticalLayout> body;
	QPointer<Ui::FlatLabel> balanceLabel;
};

void BuildUserTabBody(
	not_null<Ui::GenericBox*> box,
	base::weak_ptr<Window::SessionController> controllerWeak,
	const std::shared_ptr<UserBoxState> &state);

void RefreshUserTabBodyNow(
		not_null<Ui::GenericBox*> box,
		base::weak_ptr<Window::SessionController> controllerWeak,
		const std::shared_ptr<UserBoxState> &state) {
	if (!state->contentHost) {
		return;
	}
	if (state->body) {
		delete state->body;
	}
	state->body = state->contentHost->add(
		object_ptr<Ui::VerticalLayout>(state->contentHost));
	if (state->balanceLabel) {
		UpdateBalanceLabel(state->balanceLabel, Client::Instance().lastBalance());
	}
	BuildUserTabBody(box, controllerWeak, state);
}

void ScheduleRefreshUserTabBody(
		QPointer<Ui::GenericBox> boxWeak,
		base::weak_ptr<Window::SessionController> controllerWeak,
		const std::shared_ptr<UserBoxState> &state) {
	if (!boxWeak) {
		return;
	}
	Ui::PostponeCall(boxWeak, [=] {
		if (boxWeak) {
			RefreshUserTabBodyNow(boxWeak, controllerWeak, state);
		}
	});
}

void AddAuthShortcutIfNeeded(
		QPointer<Ui::GenericBox> boxWeak,
		base::weak_ptr<Window::SessionController> controllerWeak,
		not_null<Ui::VerticalLayout*> body,
		int httpStatus,
		const QString &errText) {
	body->add(
		object_ptr<Ui::FlatLabel>(
			body,
			rpl::single(errText),
			st::luxuryFunStatMetaLabel),
		st::luxuryFunStatControlsPadding);
	if (httpStatus == 401 || httpStatus == 403) {
		const auto openSettings = body->add(
			object_ptr<Ui::RoundButton>(
				body,
				tr::luxury_FunStatOpenSettings(),
				st::luxuryFunStatActionButton),
			st::luxuryFunStatControlsPadding);
		openSettings->setClickedCallback([=] {
			if (boxWeak) {
				boxWeak->closeBox();
			}
			if (const auto strong = controllerWeak.get()) {
				strong->showSettings(Settings::LuxuryFunStat::Id());
			}
		});
	}
}

void RebuildTabBar(
		QPointer<Ui::GenericBox> boxWeak,
		base::weak_ptr<Window::SessionController> controllerWeak,
		const std::shared_ptr<UserBoxState> &state) {
	if (!state->tabBarHost) {
		return;
	}
	if (state->tabGrid) {
		delete state->tabGrid;
	}
	struct TabDef {
		UserTab tab;
		rpl::producer<QString> label;
	};
	const std::array<TabDef, 8> defs = {{
		{ UserTab::Overview, tr::luxury_FunStatTabOverview() },
		{ UserTab::Names, tr::luxury_FunStatTabNames() },
		{ UserTab::Usernames, tr::luxury_FunStatTabUsernames() },
		{ UserTab::Groups, tr::luxury_FunStatTabGroups() },
		{ UserTab::Messages, tr::luxury_FunStatTabMessages() },
		{ UserTab::Gifts, tr::luxury_FunStatTabGifts() },
		{ UserTab::Stickers, tr::luxury_FunStatTabStickers() },
		{ UserTab::CommonGroups, tr::luxury_FunStatTabCommonGroups() },
	}};

	const auto grid = state->tabBarHost->add(
		object_ptr<Ui::RpWidget>(state->tabBarHost),
		st::luxuryFunStatControlsPadding);
	state->tabGrid = grid;

	auto buttons = std::make_shared<std::vector<QPointer<Ui::RoundButton>>>();
	for (const auto &def : defs) {
		const auto isActive = (def.tab == state->tab);
		const auto btn = Ui::CreateChild<Ui::RoundButton>(
			grid,
			def.label,
			isActive
				? st::luxuryFunStatTabButton
				: st::luxuryFunStatSecondaryButton);
		btn->setClickedCallback([=, tab = def.tab] {
			if (state->tab == tab) {
				return;
			}
			state->tab = tab;
			if (boxWeak) {
				Ui::PostponeCall(boxWeak, [=] {
					if (boxWeak) {
						RebuildTabBar(boxWeak, controllerWeak, state);
						RefreshUserTabBodyNow(boxWeak, controllerWeak, state);
					}
				});
			}
		});
		btn->show();
		buttons->push_back(btn);
	}

	const auto layoutGrid = [=](int w) {
		if (w <= 0) {
			return;
		}
		const auto gap = st::luxuryFunStatCardRowSkip;
		const auto rowH = st::luxuryFunStatTabButton.height;
		const auto colW = std::max(1, (w - gap * (kTabsPerRow - 1)) / kTabsPerRow);
		for (size_t i = 0; i != buttons->size(); ++i) {
			if (const auto btn = (*buttons)[i]) {
				const auto row = int(i) / kTabsPerRow;
				const auto col = int(i) % kTabsPerRow;
				btn->resize(colW, rowH);
				btn->moveToLeft(col * (colW + gap), row * (rowH + gap), w);
			}
		}
		const auto rows = (int(buttons->size()) + kTabsPerRow - 1) / kTabsPerRow;
		grid->resize(w, rows * rowH + std::max(0, rows - 1) * gap);
	};

	grid->widthValue() | rpl::on_next(layoutGrid, grid->lifetime());
	layoutGrid(state->tabBarHost->width());
}

void BuildUserTabBody(
		not_null<Ui::GenericBox*> box,
		base::weak_ptr<Window::SessionController> controllerWeak,
		const std::shared_ptr<UserBoxState> &state) {
	const auto body = state->body.data();
	if (!body) {
		return;
	}
	const auto boxWeak = QPointer<Ui::GenericBox>(box);
	const auto scheduleRefresh = [=] {
		ScheduleRefreshUserTabBody(boxWeak, controllerWeak, state);
	};

	if (state->loading) {
		body->add(
			object_ptr<Ui::FlatLabel>(
				body,
				tr::luxury_FunStatLoading(),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatControlsPadding);
		return;
	}
	if (!state->error.isEmpty()) {
		body->add(
			object_ptr<Ui::FlatLabel>(
				body,
				rpl::single(state->error),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatControlsPadding);
		state->error.clear();
	}

	switch (state->tab) {
	case UserTab::Overview: {
		if (state->min) {
			const auto &m = *state->min;
			AddKeyValueLine(body, tr::luxury_FunStatMessagesLabel(tr::now), FmtCount(m.totalMsgCount));
			AddKeyValueLine(body, tr::luxury_FunStatGroupsLabel(tr::now), u"%1 (%2 %3)"_q
				.arg(FmtCount(m.totalGroups))
				.arg(tr::luxury_FunStatAdminIn(tr::now))
				.arg(FmtCount(m.admInGroups)));
			AddKeyValueLine(
				body,
				tr::luxury_FunStatActivityLabel(tr::now),
				u"%1 – %2"_q.arg(FmtDate(m.firstMsgDate), FmtDate(m.lastMsgDate)));
			AddKeyValueLine(
				body,
				tr::luxury_FunStatHistoryCountsLabel(tr::now),
				u"%1 / %2"_q.arg(FmtCount(m.namesCount), FmtCount(m.usernamesCount)));
		} else {
			body->add(
				object_ptr<Ui::FlatLabel>(
					body,
					tr::luxury_FunStatNoSummary(),
					st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		}
		if (state->rep) {
			const auto &r = *state->rep;
			AddKeyValueLine(
				body,
				tr::luxury_FunStatReputationLabel(tr::now),
				u"%1 (%2: %3, +%4 / -%5)"_q
					.arg(r.reputationName.empty() ? u"—"_q : QStr(r.reputationName))
					.arg(QString::number(r.bayesianAverage, 'f', 2))
					.arg(FmtCount(r.numVotes))
					.arg(FmtCount(r.positiveCount))
					.arg(FmtCount(r.negativeCount)));
		}
		if (state->full) {
			const auto &f = *state->full;
			Ui::AddSkip(body);
			AddKeyValueLine(body, tr::luxury_FunStatLangLabel(tr::now), QStr(f.langCode));
			AddKeyValueLine(body, tr::luxury_FunStatUniqueLabel(tr::now), FmtPercent(f.uniquePercent));
			AddKeyValueLine(body, tr::luxury_FunStatRepliesLabel(tr::now), FmtPercent(f.replyPercent));
			AddKeyValueLine(body, tr::luxury_FunStatMediaLabel(tr::now), FmtPercent(f.mediaPercent));
			AddKeyValueLine(body, tr::luxury_FunStatLinksLabel(tr::now), FmtPercent(f.linkPercent));
			AddKeyValueLine(
				body,
				tr::luxury_FunStatVoiceCirclesLabel(tr::now),
				u"%1 / %2"_q.arg(FmtCount(f.voiceCount), FmtCount(f.circleCount)));
			AddKeyValueLine(
				body,
				tr::luxury_FunStatStarsGiftsLabel(tr::now),
				u"%1 (lvl %2) / %3"_q
					.arg(QString::number(f.starsVal, 'f', 0))
					.arg(f.starsLevel)
					.arg(FmtCount(f.giftCount)));
			if (f.favoriteChat && !f.favoriteChat->title.empty()) {
				AddKeyValueLine(
					body,
					tr::luxury_FunStatFavoriteChatLabel(tr::now),
					QStr(f.favoriteChat->title));
			}
			if (f.birthDay > 0 && f.birthMonth > 0) {
				const auto bday = (f.birthYear > 0)
					? u"%1.%2.%3"_q.arg(f.birthDay, 2, 10, QChar('0'))
						.arg(f.birthMonth, 2, 10, QChar('0'))
						.arg(f.birthYear)
					: u"%1.%2"_q.arg(f.birthDay, 2, 10, QChar('0'))
						.arg(f.birthMonth, 2, 10, QChar('0'));
				AddKeyValueLine(body, tr::luxury_FunStatBirthdayLabel(tr::now), bday);
			}
			AddKeyValueLine(body, tr::luxury_FunStatAboutLabel(tr::now), QStr(f.about));
			AddKeyValueLine(body, tr::luxury_FunStatMediaUsageLabel(tr::now), QStr(f.mediaUsageSummary));
		} else {
			const auto loadFull = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadFullStats(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			loadFull->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserStatsFull(
					state->userId,
					[=](ApiResult<UserStatsFull> res) {
						state->loading = false;
						if (res.ok) {
							state->full = std::move(res.data);
							state->min = state->full->min;
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		}
	} break;

	case UserTab::Names: {
		if (!state->names) {
			const auto btn = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadNames(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			btn->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserNames(
					state->userId,
					[=](ApiResult<std::vector<HistoryEntry>> res) {
						state->loading = false;
						if (res.ok) {
							state->names = std::move(res.data);
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		} else if (state->names->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &entry : *state->names) {
				const auto name = QStr(entry.value);
				AddCopyCard(box, body, name, FmtDate(entry.dateTime), name);
			}
		}
	} break;

	case UserTab::Usernames: {
		if (!state->usernames) {
			const auto btn = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadUsernames(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			btn->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserUsernames(
					state->userId,
					[=](ApiResult<std::vector<HistoryEntry>> res) {
						state->loading = false;
						if (res.ok) {
							state->usernames = std::move(res.data);
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		} else if (state->usernames->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &entry : *state->usernames) {
				const auto uname = QStr(entry.value);
				const auto display = uname.startsWith(QChar('@')) ? uname : (QChar('@') + uname);
				AddCopyCard(box, body, display, FmtDate(entry.dateTime), display);
				const auto usageBtn = body->add(
					object_ptr<Ui::RoundButton>(
						body,
						rpl::single(tr::luxury_FunStatCheckUsernameUsage(
							tr::now,
							lt_username,
							display)),
						st::luxuryFunStatSecondaryButton),
					st::luxuryFunStatRowMargin);
				usageBtn->setClickedCallback([=] {
					state->loading = true;
					state->lastCheckedUsername = display;
					scheduleRefresh();
					Client::Instance().fetchUsernameUsage(
						display,
						[=](ApiResult<UsernameUsageInfo> res) {
							state->loading = false;
							if (res.ok) {
								state->lastUsernameUsage = std::move(res.data);
							} else {
								state->error = FmtError(res.meta, res.httpStatus);
							}
							scheduleRefresh();
						});
				});
			}
			if (state->lastUsernameUsage) {
				Ui::AddSkip(body);
				const auto &u = *state->lastUsernameUsage;
				body->add(
					object_ptr<Ui::FlatLabel>(
						body,
						rpl::single(Ui::Text::Bold(state->lastCheckedUsername)),
						st::luxuryFunStatTitleLabel),
					st::luxuryFunStatRowMargin);
				auto joinStrings = [](const std::vector<std::string> &v) {
					QStringList out;
					for (const auto &s : v) {
						out.push_back(QStr(s));
					}
					return out.join(u", "_q);
				};
				AddKeyValueLine(body, tr::luxury_FunStatActualUsersLabel(tr::now), joinStrings(u.actualUsers));
				AddKeyValueLine(body, tr::luxury_FunStatPastUsersLabel(tr::now), joinStrings(u.pastUsers));
				AddKeyValueLine(body, tr::luxury_FunStatActualChatsLabel(tr::now), joinStrings(u.actualGroupsOrChannels));
				AddKeyValueLine(body, tr::luxury_FunStatMentionsLabel(tr::now), joinStrings(u.mentions));
			}
		}
	} break;

	case UserTab::Groups: {
		if (!state->groups) {
			const auto btn = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadGroups(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			btn->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserGroups(
					state->userId,
					[=](ApiResult<std::vector<UserGroupEntry>> res) {
						state->loading = false;
						if (res.ok) {
							state->groups = std::move(res.data);
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		} else if (state->groups->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &g : *state->groups) {
				const auto title = !g.chat.title.empty()
					? QStr(g.chat.title)
					: QString::number(g.chat.id);
				const auto flags = QStringList{
					FmtCount(g.messagesCount) + u" msg"_q,
					u"%1 – %2"_q.arg(FmtDate(g.firstMessage), FmtDate(g.lastMessage)),
					g.isAdmin ? u"Admin"_q : QString(),
					g.isLeft ? u"Left"_q : QString(),
				};
				auto filtered = QStringList();
				for (const auto &f : flags) {
					if (!f.isEmpty()) {
						filtered.push_back(f);
					}
				}
				const auto sub = (!g.chat.username.empty()
					? (u"@"_q + QStr(g.chat.username) + u" • "_q)
					: QString()) + filtered.join(u" • "_q);
				AddCopyCard(box, body, title, sub, QString::number(g.chat.id));
			}
		}
	} break;

	case UserTab::Messages: {
		const auto filterField = body->add(
			object_ptr<Ui::InputField>(
				body,
				st::defaultInputField,
				tr::luxury_FunStatMessagesFilterPlaceholder(),
				state->msgQuery),
			st::luxuryFunStatInputPadding);
		const auto fieldWeak = QPointer<Ui::InputField>(filterField);
		const auto runSearch = [=](int page) {
			if (fieldWeak) {
				state->msgQuery = fieldWeak->getLastText();
			}
			state->msgPage = std::max(page, 1);
			state->loading = true;
			scheduleRefresh();
			Client::Instance().fetchUserMessages(
				state->userId,
				std::nullopt,
				state->msgQuery,
				state->msgPage,
				kDefaultPageSize,
				[=](ApiResult<PagedMessages> res) {
					state->loading = false;
					if (res.ok) {
						state->messages = std::move(res.data);
					} else {
						state->error = FmtError(res.meta, res.httpStatus);
					}
					scheduleRefresh();
				});
		};
		filterField->submits() | rpl::on_next([=] {
			runSearch(1);
		}, filterField->lifetime());

		const auto loadBtn = body->add(
			object_ptr<Ui::RoundButton>(
				body,
				tr::luxury_FunStatLoadMessages(),
				st::luxuryFunStatActionButton),
			st::luxuryFunStatControlsPadding);
		loadBtn->setClickedCallback([=] { runSearch(1); });

		if (state->messages) {
			const auto &p = state->messages->paging;
			body->add(
				object_ptr<Ui::FlatLabel>(
					body,
					rpl::single(u"%1: %2 / %3"_q
						.arg(FmtCount(p.total))
						.arg(p.currentPage)
						.arg(std::max(1, p.totalPages))),
					st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			for (const auto &m : state->messages->items) {
				const auto head = u"%1 • %2"_q.arg(
					m.group.title.empty() ? QString::number(m.group.id) : QStr(m.group.title),
					FmtDate(m.date));
				const auto text = !m.text.empty()
					? QStr(m.text)
					: (u"[%1]"_q.arg(QStr(m.mediaName)));
				AddCopyCard(box, body, text, head, text);
			}
			if (p.currentPage > 1) {
				const auto prev = body->add(
					object_ptr<Ui::RoundButton>(body, tr::luxury_FunStatPrevPage(), st::luxuryFunStatSecondaryButton),
					st::luxuryFunStatRowMargin);
				prev->setClickedCallback([=] { runSearch(p.currentPage - 1); });
			}
			if (p.currentPage < p.totalPages) {
				const auto next = body->add(
					object_ptr<Ui::RoundButton>(body, tr::luxury_FunStatNextPage(), st::luxuryFunStatSecondaryButton),
					st::luxuryFunStatRowMargin);
				next->setClickedCallback([=] { runSearch(p.currentPage + 1); });
			}
		}
	} break;

	case UserTab::Gifts: {
		if (!state->gifts) {
			const auto btn = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadGifts(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			btn->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserGiftsRelation(
					state->userId,
					state->giftsPage,
					kDefaultPageSize,
					[=](ApiResult<std::vector<GiftRelationEntry>> res) {
						state->loading = false;
						if (res.ok) {
							state->gifts = std::move(res.data);
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		} else if (state->gifts->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &g : *state->gifts) {
				const auto fromName = u"%1 %2"_q.arg(QStr(g.fromFirstName), QStr(g.fromLastName)).trimmed();
				const auto toName = u"%1 %2"_q.arg(QStr(g.toFirstName), QStr(g.toLastName)).trimmed();
				const auto primary = u"%1 → %2"_q.arg(
					fromName.isEmpty() ? QString::number(g.fromUserId) : fromName,
					toName.isEmpty() ? QString::number(g.toUserId) : toName);
				const auto sub = FmtDate(g.lastGiftDate);
				AddCopyCard(box, body, primary, sub, primary);
			}
		}
	} break;

	case UserTab::Stickers: {
		if (!state->stickers) {
			const auto btn = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadStickers(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			btn->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserStickers(
					state->userId,
					[=](ApiResult<std::vector<StickerPackEntry>> res) {
						state->loading = false;
						if (res.ok) {
							state->stickers = std::move(res.data);
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		} else if (state->stickers->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &s : *state->stickers) {
				const auto title = !s.title.empty() ? QStr(s.title) : QStr(s.shortName);
				const auto link = !s.shortName.empty()
					? (u"https://t.me/addstickers/"_q + QStr(s.shortName))
					: QString::number(s.stickerSetId);
				const auto sub = u"%1 (%2) • %3"_q
					.arg(FmtCount(s.stickersCount))
					.arg(FmtDate(s.lastSeen), link);
				AddCopyCard(box, body, title, sub, link);
			}
		}
	} break;

	case UserTab::CommonGroups: {
		if (!state->commonGroups) {
			const auto btn = body->add(
				object_ptr<Ui::RoundButton>(
					body,
					tr::luxury_FunStatLoadCommonGroups(),
					st::luxuryFunStatActionButton),
				st::luxuryFunStatControlsPadding);
			btn->setClickedCallback([=] {
				state->loading = true;
				scheduleRefresh();
				Client::Instance().fetchUserCommonGroupsStat(
					state->userId,
					[=](ApiResult<std::vector<CommonGroupStatEntry>> res) {
						state->loading = false;
						if (res.ok) {
							state->commonGroups = std::move(res.data);
						} else {
							state->error = FmtError(res.meta, res.httpStatus);
						}
						scheduleRefresh();
					});
			});
		} else if (state->commonGroups->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &c : *state->commonGroups) {
				const auto name = u"%1 %2"_q.arg(QStr(c.firstName), QStr(c.lastName)).trimmed();
				const auto title = !name.isEmpty() ? name : QString::number(c.userId);
				const auto sub = u"%1 • %2"_q.arg(
					c.username.empty() ? QString::number(c.userId) : (u"@"_q + QStr(c.username)),
					FmtCount(c.commonGroups));
				AddCopyCard(box, body, title, sub, QString::number(c.userId));
			}
		}
	} break;
	}
}

} // namespace

void ShowUserBox(
		not_null<Window::SessionController*> controller,
		not_null<UserData*> user,
		std::optional<UserStatsMin> initialMin,
		std::optional<UserReputation> initialRep) {
	const auto userId = int64_t(peerToUser(user->id).bare);
	const auto peerName = user->name();
	const auto controllerWeak = base::make_weak(controller);

	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setWidth(st::luxuryFunStatBoxWidth);
		box->setTitle(rpl::single(u"FunStat — "_q + peerName));

		auto state = std::make_shared<UserBoxState>();
		state->userId = userId;
		state->min = std::move(initialMin);
		state->rep = std::move(initialRep);

		const auto content = box->verticalLayout();
		content->add(
			object_ptr<Ui::FlatLabel>(
				content,
				rpl::single(u"ID: %1"_q.arg(userId)),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatControlsPadding);

		state->balanceLabel = content->add(
			object_ptr<Ui::FlatLabel>(
				content,
				rpl::single(QString()),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatInputPadding);
		UpdateBalanceLabel(state->balanceLabel, Client::Instance().lastBalance());

		state->tabBarHost = content->add(object_ptr<Ui::VerticalLayout>(content));
		Ui::AddDivider(content);
		state->contentHost = content->add(object_ptr<Ui::VerticalLayout>(content));

		const auto boxWeak = QPointer<Ui::GenericBox>(box);
		RebuildTabBar(boxWeak, controllerWeak, state);
		RefreshUserTabBodyNow(box, controllerWeak, state);

		box->addButton(tr::lng_close(), [=] {
			if (boxWeak) {
				boxWeak->closeBox();
			}
		});
	}));
}

void ShowGroupBox(
		not_null<Window::SessionController*> controller,
		not_null<PeerData*> peer) {
	const auto groupId = PeerBotApiId(peer);
	const auto title = peer->name();
	const auto controllerWeak = base::make_weak(controller);

	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setWidth(st::luxuryFunStatBoxWidth);
		box->setTitle(rpl::single(u"FunStat — "_q + title));

		const auto content = box->verticalLayout();
		content->add(
			object_ptr<Ui::FlatLabel>(
				content,
				rpl::single(u"ID: %1"_q.arg(groupId)),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatControlsPadding);

		const auto balanceLabel = content->add(
			object_ptr<Ui::FlatLabel>(
				content,
				rpl::single(QString()),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatInputPadding);
		UpdateBalanceLabel(balanceLabel, Client::Instance().lastBalance());

		const auto resultsHost = content->add(object_ptr<Ui::VerticalLayout>(content));
		struct GroupBoxState {
			QPointer<Ui::VerticalLayout> current;
		};
		auto state = std::make_shared<GroupBoxState>();
		const auto boxWeak = QPointer<Ui::GenericBox>(box);
		const auto resetResults = [=] {
			if (state->current) {
				delete state->current;
			}
			state->current = resultsHost->add(object_ptr<Ui::VerticalLayout>(resultsHost));
			if (balanceLabel) {
				UpdateBalanceLabel(balanceLabel, Client::Instance().lastBalance());
			}
			return state->current.data();
		};

		const auto infoBtn = content->add(
			object_ptr<Ui::RoundButton>(
				content,
				tr::luxury_FunStatLoadGroupInfo(),
				st::luxuryFunStatActionButton),
			st::luxuryFunStatControlsPadding);
		infoBtn->setClickedCallback([=] {
			Ui::PostponeCall(boxWeak, [=] {
				if (!boxWeak) {
					return;
				}
				auto *body = resetResults();
				body->add(
					object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatLoading(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
				Client::Instance().fetchGroupInfo(groupId, [=](ApiResult<GroupInfo> res) {
					if (!boxWeak) {
						return;
					}
					Ui::PostponeCall(boxWeak, [=] {
						if (!boxWeak) {
							return;
						}
						auto *out = resetResults();
						if (!res.ok) {
							AddAuthShortcutIfNeeded(boxWeak, controllerWeak, out, res.httpStatus, FmtError(res.meta, res.httpStatus));
							return;
						}
						const auto &g = res.data;
						AddKeyValueLine(out, tr::luxury_FunStatGroupTitleLabel(tr::now), QStr(g.chat.title));
						AddKeyValueLine(out, tr::luxury_FunStatUsernameLabel(tr::now), g.chat.username.empty() ? QString() : (u"@"_q + QStr(g.chat.username)));
						AddKeyValueLine(out, tr::luxury_FunStatLinkLabel(tr::now), QStr(g.chat.link));
						if (g.membersCount) {
							AddKeyValueLine(out, tr::luxury_FunStatMembersCountLabel(tr::now), FmtCount(*g.membersCount));
						}
						if (g.messagesCount) {
							AddKeyValueLine(out, tr::luxury_FunStatMessagesLabel(tr::now), FmtCount(*g.messagesCount));
						}
						AddKeyValueLine(out, tr::luxury_FunStatAboutLabel(tr::now), QStr(g.description));
					});
				});
			});
		});

		const auto membersBtn = content->add(
			object_ptr<Ui::RoundButton>(
				content,
				tr::luxury_FunStatLoadGroupMembers(),
				st::luxuryFunStatActionButton),
			st::luxuryFunStatControlsPadding);
		membersBtn->setClickedCallback([=] {
			Ui::PostponeCall(boxWeak, [=] {
				if (!boxWeak) {
					return;
				}
				auto *body = resetResults();
				body->add(
					object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatLoading(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
				Client::Instance().fetchGroupMembers(groupId, [=](ApiResult<std::vector<GroupMemberEntry>> res) {
					if (!boxWeak) {
						return;
					}
					Ui::PostponeCall(boxWeak, [=] {
						if (!boxWeak) {
							return;
						}
						auto *out = resetResults();
						if (!res.ok) {
							AddAuthShortcutIfNeeded(boxWeak, controllerWeak, out, res.httpStatus, FmtError(res.meta, res.httpStatus));
							return;
						}
						if (res.data.empty()) {
							out->add(
								object_ptr<Ui::FlatLabel>(out, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
								st::luxuryFunStatControlsPadding);
							return;
						}
						for (const auto &m : res.data) {
							const auto full = u"%1 %2"_q.arg(QStr(m.firstName), QStr(m.lastName)).trimmed();
							const auto titleLine = !full.isEmpty() ? full : (!m.name.empty() ? QStr(m.name) : QString::number(m.id));
							const auto uname = m.username.empty() ? QString() : (u"@"_q + QStr(m.username));
							const auto sub = u"%1 • ID %2%3%4"_q
								.arg(uname.isEmpty() ? QString() : uname)
								.arg(m.id)
								.arg(m.isAdmin ? u" • Admin"_q : QString())
								.arg(m.todayMsg > 0 ? u" • today %1"_q.arg(m.todayMsg) : QString());
							AddCopyCard(boxWeak, out, titleLine, sub, QString::number(m.id));
						}
					});
				});
			});
		});

		box->addButton(tr::lng_close(), [=] {
			if (boxWeak) {
				boxWeak->closeBox();
			}
		});
	}));
}

void ShowTextSearchBox(
		not_null<Window::SessionController*> controller) {
	const auto controllerWeak = base::make_weak(controller);
	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setWidth(st::luxuryFunStatBoxWidth);
		box->setTitle(tr::luxury_FunStatGlobalSearch());

		const auto content = box->verticalLayout();
		const auto field = content->add(
			object_ptr<Ui::InputField>(
				content,
				st::defaultInputField,
				tr::luxury_FunStatGlobalSearchPlaceholder(),
				QString()),
			st::luxuryFunStatInputPadding);
		const auto balanceLabel = content->add(
			object_ptr<Ui::FlatLabel>(
				content,
				rpl::single(QString()),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatInputPadding);
		UpdateBalanceLabel(balanceLabel, Client::Instance().lastBalance());

		const auto resultsHost = content->add(object_ptr<Ui::VerticalLayout>(content));
		struct SearchState {
			QPointer<Ui::VerticalLayout> current;
		};
		auto state = std::make_shared<SearchState>();
		const auto boxWeak = QPointer<Ui::GenericBox>(box);
		const auto fieldWeak = QPointer<Ui::InputField>(field);

		auto run = std::make_shared<std::function<void(int)>>();
		*run = [=](int page) {
			if (!boxWeak || !fieldWeak) {
				return;
			}
			const auto query = fieldWeak->getLastText().trimmed();
			if (query.isEmpty()) {
				return;
			}
			Ui::PostponeCall(boxWeak, [=] {
				if (!boxWeak) {
					return;
				}
				if (state->current) {
					delete state->current;
				}
				state->current = resultsHost->add(object_ptr<Ui::VerticalLayout>(resultsHost));
				state->current->add(
					object_ptr<Ui::FlatLabel>(state->current, tr::luxury_FunStatLoading(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
				Client::Instance().fetchTextSearch(
					query,
					page,
					kDefaultPageSize,
					[=](ApiResult<PagedTextSearch> res) {
						if (!boxWeak) {
							return;
						}
						Ui::PostponeCall(boxWeak, [=] {
							if (!boxWeak) {
								return;
							}
							if (state->current) {
								delete state->current;
							}
							state->current = resultsHost->add(object_ptr<Ui::VerticalLayout>(resultsHost));
							if (balanceLabel) {
								UpdateBalanceLabel(balanceLabel, Client::Instance().lastBalance());
							}
							if (!res.ok) {
								AddAuthShortcutIfNeeded(boxWeak, controllerWeak, state->current, res.httpStatus, FmtError(res.meta, res.httpStatus));
								return;
							}
							const auto &p = res.data.paging;
							state->current->add(
								object_ptr<Ui::FlatLabel>(
									state->current,
									rpl::single(u"%1: %2 / %3"_q
										.arg(FmtCount(p.total))
										.arg(p.currentPage)
										.arg(std::max(1, p.totalPages))),
									st::luxuryFunStatMetaLabel),
								st::luxuryFunStatControlsPadding);
							for (const auto &item : res.data.items) {
								const auto who = !item.username.empty()
									? (u"@"_q + QStr(item.username))
									: QStr(item.name);
								const auto sub = u"%1 • %2 • %3"_q
									.arg(who, item.group.title.empty() ? QString::number(item.group.id) : QStr(item.group.title), FmtDate(item.date));
								AddCopyCard(boxWeak, state->current, QStr(item.text), sub, QStr(item.text));
							}
							if (p.currentPage > 1) {
								const auto prev = state->current->add(
									object_ptr<Ui::RoundButton>(state->current, tr::luxury_FunStatPrevPage(), st::luxuryFunStatSecondaryButton),
									st::luxuryFunStatRowMargin);
								prev->setClickedCallback([=] { (*run)(p.currentPage - 1); });
							}
							if (p.currentPage < p.totalPages) {
								const auto next = state->current->add(
									object_ptr<Ui::RoundButton>(state->current, tr::luxury_FunStatNextPage(), st::luxuryFunStatSecondaryButton),
									st::luxuryFunStatRowMargin);
								next->setClickedCallback([=] { (*run)(p.currentPage + 1); });
							}
						});
					});
			});
		};

		field->submits() | rpl::on_next([=] { (*run)(1); }, field->lifetime());
		const auto searchBtn = content->add(
			object_ptr<Ui::RoundButton>(
				content,
				tr::luxury_FunStatGlobalSearchButton(),
				st::luxuryFunStatActionButton),
			st::luxuryFunStatControlsPadding);
		searchBtn->setClickedCallback([=] { (*run)(1); });

		box->setFocusCallback([=] {
			if (fieldWeak) {
				fieldWeak->setFocusFast();
			}
		});
		box->addButton(tr::lng_close(), [=] {
			if (boxWeak) {
				boxWeak->closeBox();
			}
		});
	}));
}

} // namespace Luxury::FunStat
