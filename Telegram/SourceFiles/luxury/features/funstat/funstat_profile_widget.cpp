/*
This file is part of LuxuryGram Desktop,
the official desktop application for the Telegram messaging service.

For license and copyright information please follow this link:
https://github.com/telegramdesktop/tdesktop/blob/master/LEGAL
*/
#include "luxury/features/funstat/funstat_profile_widget.h"

#include "data/data_peer.h"
#include "data/data_user.h"
#include "lang_auto.h"
#include "luxury/features/funstat/funstat_box.h"
#include "luxury/features/funstat/funstat_client.h"
#include "luxury/features/funstat/funstat_parser.h"
#include "luxury/features/funstat/funstat_types.h"
#include "luxury/luxury_settings.h"
#include "luxury/ui/settings/settings_funstat.h"
#include "base/weak_ptr.h"
#include "styles/style_layers.h"
#include "styles/style_luxury_styles.h"
#include "ui/effects/animations.h"
#include "ui/painter.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/labels.h"
#include "ui/wrap/slide_wrap.h"
#include "ui/wrap/vertical_layout.h"
#include "window/window_session_controller.h"

#include <QtCore/QPointer>

#include <memory>
#include <optional>

namespace Luxury::FunStat {
namespace {

struct ProfileCardState {
	std::optional<UserStatsMin> min;
	std::optional<UserReputation> rep;
	bool loading = false;
	bool authError = false;
	bool loadedOnce = false;
	int64_t userId = 0;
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

		_badgeLabel = Ui::CreateChild<Ui::FlatLabel>(
			_header,
			rpl::single(QString()),
			st::luxuryFunStatMetaLabel);
		_badgeLabel->setAttribute(Qt::WA_TransparentForMouseEvents);

		_actionLabel = Ui::CreateChild<Ui::FlatLabel>(
			_header,
			isUser ? tr::luxury_FunStatProfileDetails() : tr::luxury_FunStatGroupOpen(),
			st::luxuryFunStatActionLabel);
		_actionLabel->setAttribute(Qt::WA_TransparentForMouseEvents);

		if (isUser) {
			_line1 = _layout->add(
				object_ptr<Ui::FlatLabel>(
					_layout,
					tr::luxury_FunStatLoading(),
					st::luxuryFunStatMetaLabel));
			_line1->setAttribute(Qt::WA_TransparentForMouseEvents);

			_line2 = _layout->add(
				object_ptr<Ui::FlatLabel>(
					_layout,
					rpl::single(QString()),
					st::luxuryFunStatMetaLabel));
			_line2->setAttribute(Qt::WA_TransparentForMouseEvents);
		} else {
			_line1 = _layout->add(
				object_ptr<Ui::FlatLabel>(
					_layout,
					tr::luxury_FunStatGroupSubtitle(),
					st::luxuryFunStatMetaLabel));
			_line1->setAttribute(Qt::WA_TransparentForMouseEvents);
		}

		widthValue() | rpl::on_next([=](int w) {
			layoutGeometry(w);
		}, lifetime());
	}

	void applyState(const ProfileCardState &state) {
		if (!_isUser) {
			return;
		}
		if (state.rep) {
			const auto &r = *state.rep;
			const auto repTitle = r.reputationName.empty()
				? QString::number(r.bayesianAverage, 'f', 1)
				: u"%1 (%2)"_q
					.arg(QString::fromStdString(r.reputationName))
					.arg(QString::number(r.bayesianAverage, 'f', 1));
			_badgeLabel->setText(repTitle);
			_hasBadge = !repTitle.isEmpty();
		} else {
			_badgeLabel->setText(QString());
			_hasBadge = false;
		}

		if (state.authError) {
			_line1->setText(tr::luxury_FunStatErrorAuth(tr::now));
			if (_line2) {
				const auto t = tr::luxury_FunStatTapForSettings(tr::now);
				_line2->setText(t);
				_hasLine2 = !t.isEmpty();
			}
		} else if (state.loading && !state.min) {
			_line1->setText(tr::luxury_FunStatLoading(tr::now));
			if (_line2) {
				_line2->setText(QString());
				_hasLine2 = false;
			}
		} else if (state.min) {
			const auto &m = *state.min;
			const auto msgStr = QString::fromStdString(FormatCount(m.totalMsgCount));
			const auto grpStr = QString::fromStdString(FormatCount(m.totalGroups));
			const auto admStr = QString::fromStdString(FormatCount(m.admInGroups));
			_line1->setText(tr::luxury_FunStatProfileLine1(
				tr::now,
				lt_messages,
				msgStr,
				lt_groups,
				grpStr,
				lt_admins,
				admStr));
			if (_line2) {
				const auto first = m.firstMsgDate.empty()
					? u"—"_q
					: QString::fromStdString(FormatIsoDate(m.firstMsgDate));
				const auto last = m.lastMsgDate.empty()
					? u"—"_q
					: QString::fromStdString(FormatIsoDate(m.lastMsgDate));
				const auto line2Text = tr::luxury_FunStatProfileLine2(
					tr::now,
					lt_first,
					first,
					lt_last,
					last,
					lt_names,
					QString::fromStdString(FormatCount(m.namesCount)),
					lt_usernames,
					QString::fromStdString(FormatCount(m.usernamesCount)));
				_line2->setText(line2Text);
				_hasLine2 = !line2Text.isEmpty();
			}
		} else {
			_line1->setText(tr::luxury_FunStatNoSummary(tr::now));
			if (_line2) {
				_line2->setText(QString());
				_hasLine2 = false;
			}
		}
		layoutGeometry(width());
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
			isOver() ? 0.92 : 0.48);
		p.setPen(QPen(st::shadowFg, st::luxuryFunStatCardBorderWidth));
		p.setBrush(bg);
		p.drawRoundedRect(
			r.adjusted(0, 0, -1, -1),
			st::luxuryFunStatCardRadius,
			st::luxuryFunStatCardRadius);
	}

private:
	void layoutGeometry(int w) {
		if (w <= 0) {
			return;
		}
		const auto &pad = st::luxuryFunStatCardInnerPadding;
		const auto innerW = std::max(1, w - pad.left() - pad.right());

		_titleLabel->resizeToNaturalWidth(innerW);
		_actionLabel->resizeToNaturalWidth(innerW);
		_badgeLabel->resizeToNaturalWidth(innerW);

		const auto headerH = std::max({
			_titleLabel->height(),
			_actionLabel->height(),
			_badgeLabel->height(),
		}) + st::luxuryFunStatCardRowSkip;
		_header->resize(innerW, headerH);
		_titleLabel->moveToLeft(0, 0, innerW);
		_actionLabel->moveToRight(0, (headerH - st::luxuryFunStatCardRowSkip - _actionLabel->height()) / 2, innerW);
		const auto badgeLeft = _titleLabel->width() + st::luxuryFunStatCardSectionSkip;
		const auto badgeRightLimit = innerW - _actionLabel->width() - st::luxuryFunStatCardSectionSkip;
		if (badgeLeft < badgeRightLimit && _hasBadge) {
			_badgeLabel->setVisible(true);
			_badgeLabel->resizeToNaturalWidth(badgeRightLimit - badgeLeft);
			_badgeLabel->moveToLeft(badgeLeft, (headerH - st::luxuryFunStatCardRowSkip - _badgeLabel->height()) / 2, innerW);
		} else {
			_badgeLabel->setVisible(false);
		}

		if (_line2) {
			_line2->setVisible(_hasLine2);
		}

		_layout->resizeToWidth(innerW);
		_layout->moveToLeft(pad.left(), pad.top());
		resize(w, pad.top() + _layout->height() + pad.bottom());
	}

	bool _isUser = false;
	bool _hasBadge = false;
	bool _hasLine2 = false;
	Ui::VerticalLayout *_layout = nullptr;
	Ui::RpWidget *_header = nullptr;
	Ui::FlatLabel *_titleLabel = nullptr;
	Ui::FlatLabel *_badgeLabel = nullptr;
	Ui::FlatLabel *_actionLabel = nullptr;
	Ui::FlatLabel *_line1 = nullptr;
	Ui::FlatLabel *_line2 = nullptr;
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
		st::luxuryFunStatCardOuterMargin);

	auto state = std::make_shared<ProfileCardState>();
	if (user) {
		state->userId = int64_t(peerToUser(user->id).bare);
	}

	const auto cardWeak = QPointer<ProfileSummaryCard>(card);
	const auto startUserFetch = [=] {
		if (!user || state->loadedOnce || !LuxurySettings::getInstance().isFunStatActive()) {
			return;
		}
		state->loadedOnce = true;
		state->loading = true;
		state->authError = false;
		if (cardWeak) {
			cardWeak->applyState(*state);
		}

		Client::Instance().fetchUserStatsMin(
			state->userId,
			[=](ApiResult<UserStatsMin> res) {
				state->loading = false;
				if (res.httpStatus == 401 || res.httpStatus == 403) {
					state->authError = true;
				} else if (res.ok) {
					state->min = std::move(res.data);
				}
				if (cardWeak) {
					cardWeak->applyState(*state);
				}
			});
		Client::Instance().fetchUserReputation(
			state->userId,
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

	auto &settings = LuxurySettings::getInstance();
	settings.funStatApiKeyChanges() | rpl::on_next([=](const QString &) {
		state->loadedOnce = false;
		state->min = std::nullopt;
		state->rep = std::nullopt;
		state->authError = false;
		startUserFetch();
	}, wrap->lifetime());

	wrap->toggleOn(settings.funStatActiveValue());
	wrap->finishAnimating();

	settings.funStatActiveValue() | rpl::on_next([=](bool active) {
		if (active) {
			startUserFetch();
		}
	}, wrap->lifetime());

	return wrap;
}

} // namespace Luxury::FunStat
