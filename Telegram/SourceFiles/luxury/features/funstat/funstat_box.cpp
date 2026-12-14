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
#include "styles/style_basic.h"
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

#include <QtCore/QDateTime>
#include <QtCore/QPointer>
#include <QtGui/QClipboard>
#include <QtGui/QGuiApplication>

#include <algorithm>
#include <array>
#include <cstdint>
#include <memory>
#include <vector>

namespace Luxury::FunStat {
namespace {

constexpr auto kDefaultPageSize = 20;
constexpr auto kTabsPerRow = 4;
constexpr auto kListBatchSize = 100;

[[nodiscard]] int64_t FunStatPeerId(not_null<PeerData*> peer) {
	return int64_t(getBareID(peer));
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

[[nodiscard]] QString FmtDateTimeMs(int64_t ms) {
	if (ms <= 0) {
		return QString();
	}
	return QDateTime::fromMSecsSinceEpoch(ms).toString(u"dd.MM.yyyy HH:mm"_q);
}

[[nodiscard]] QString FmtTimeMs(int64_t ms) {
	if (ms <= 0) {
		return QString();
	}
	return QDateTime::fromMSecsSinceEpoch(ms).toString(u"HH:mm"_q);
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

[[nodiscard]] QString GroupTypeLabel(const ChatRef &chat) {
	if (chat.isChannel) {
		return tr::luxury_FunStatGroupTypeChannel(tr::now);
	}
	return chat.isPrivate
		? tr::luxury_FunStatGroupTypePrivate(tr::now)
		: tr::luxury_FunStatGroupTypePublic(tr::now);
}

[[nodiscard]] QColor AlphaColor(const QColor &color, float64 alpha) {
	auto out = color;
	out.setAlphaF(std::clamp(alpha, 0., 1.));
	return out;
}

enum class ButtonTone {
	Accent,
	Neutral,
	Danger,
};

enum class ButtonSize {
	Action,
	Compact,
};

class FunStatButton final : public Ui::AbstractButton {
public:
	FunStatButton(
		QWidget *parent,
		QString text,
		ButtonTone tone = ButtonTone::Accent,
		ButtonSize size = ButtonSize::Action)
	: AbstractButton(parent)
	, _text(std::move(text))
	, _tone(tone)
	, _size(size) {
		setToolTip(_text);
		updateNaturalSize();
	}

	QString accessibilityName() override {
		return _text;
	}

	void setText(QString text) {
		if (_text != text) {
			_text = std::move(text);
			setToolTip(_text);
			updateNaturalSize();
			update();
		}
	}

	void setTone(ButtonTone tone) {
		if (_tone != tone) {
			_tone = tone;
			update();
		}
	}

	void setSelected(bool selected) {
		if (_selected != selected) {
			_selected = selected;
			update();
		}
	}

	[[nodiscard]] int idealWidth() const {
		const auto &font = (_size == ButtonSize::Action)
			? st::luxuryFunStatCardTitleFont
			: st::luxuryFunStatChipFont;
		const auto hPad = st::luxuryFunStatBadgePadding.left()
			+ st::luxuryFunStatBadgePadding.right()
			+ st::luxuryFunStatTileGap * 2;
		return font->width(_text) + hPad;
	}

	[[nodiscard]] int fixedButtonHeight() const {
		return (_size == ButtonSize::Action)
			? st::luxuryFunStatActionHeight
			: st::luxuryFunStatPillHeight;
	}

protected:
	int resizeGetHeight(int) override {
		return fixedButtonHeight();
	}

	void onStateChanged(State was, StateChangeSource source) override {
		AbstractButton::onStateChanged(was, source);
		update();
	}

	void paintEvent(QPaintEvent *e) override {
		auto p = Painter(this);
		auto hq = PainterHighQualityEnabler(p);

		const auto accent = (_tone == ButtonTone::Danger)
			? st::attentionButtonFg->c
			: st::windowActiveTextFg->c;
		const auto activeLook = (_tone == ButtonTone::Accent) || _selected;
		const auto over = isOver() || isDown();

		QColor fill;
		QColor border;
		QColor textFg;
		if (activeLook) {
			fill = AlphaColor(accent, isDown() ? 0.28 : (over ? 0.22 : 0.14));
			border = AlphaColor(accent, _selected ? 0.65 : 0.45);
			textFg = (_tone == ButtonTone::Danger)
				? st::attentionButtonFg->c
				: st::windowActiveTextFg->c;
		} else {
			fill = over
				? st::windowBgOver->c
				: AlphaColor(st::windowBgOver->c, 0.55);
			border = over
				? AlphaColor(st::windowSubTextFg->c, 0.4)
				: st::shadowFg->c;
			textFg = over ? st::windowBoldFg->c : st::windowFg->c;
		}
		if (isDisabled()) {
			fill.setAlphaF(fill.alphaF() * 0.55);
			textFg.setAlphaF(0.45);
		}

		const auto inset = st::luxuryFunStatCardBorderWidth / 2.;
		const auto plate = QRectF(
			inset,
			inset,
			width() - st::luxuryFunStatCardBorderWidth,
			height() - st::luxuryFunStatCardBorderWidth);
		p.setPen(QPen(border, st::luxuryFunStatCardBorderWidth));
		p.setBrush(fill);
		p.drawRoundedRect(
			plate,
			st::luxuryFunStatPillRadius,
			st::luxuryFunStatPillRadius);

		const auto &font = (_size == ButtonSize::Action)
			? st::luxuryFunStatCardTitleFont
			: st::luxuryFunStatChipFont;
		p.setFont(font);
		p.setPen(textFg);
		const auto innerW = std::max(0, width() - st::luxuryFunStatTileGap * 2);
		const auto label = font->elided(_text, innerW);
		p.drawText(rect(), Qt::AlignCenter, label);
	}

private:
	void updateNaturalSize() {
		const auto w = idealWidth();
		setNaturalWidth(w);
		resize(w, fixedButtonHeight());
	}

	QString _text;
	ButtonTone _tone = ButtonTone::Accent;
	ButtonSize _size = ButtonSize::Action;
	bool _selected = false;

};

class HorizontalSplit final : public Ui::RpWidget {
public:
	explicit HorizontalSplit(QWidget *parent)
	: RpWidget(parent) {
	}

	template <typename Widget>
	not_null<Widget*> add(object_ptr<Widget> &&child, int stretch = 0) {
		const auto raw = Ui::AttachParentChild(this, child);
		Expects(raw != nullptr);
		const auto widget = not_null<Widget*>(raw);
		widget->heightValue(
		) | rpl::skip(1) | rpl::on_next([=] {
			if (width() > 0 && !_inResize) {
				resize(width(), resizeGetHeight(width()));
			}
		}, lifetime());
		_items.push_back({ std::move(child), raw, stretch });
		return widget;
	}

protected:
	int resizeGetHeight(int newWidth) override {
		if (newWidth <= 0 || _items.empty()) {
			return 0;
		}
		_inResize = true;
		const auto gap = st::luxuryFunStatActionBarSkip;
		const auto count = int(_items.size());
		const auto totalGap = gap * std::max(0, count - 1);
		const auto avail = std::max(1, newWidth - totalGap);

		auto fixedUsed = 0;
		auto stretchSum = 0;
		for (const auto &item : _items) {
			if (item.stretch > 0) {
				stretchSum += item.stretch;
			} else {
				item.widget->resizeToNaturalWidth(avail);
				fixedUsed += item.widget->width();
			}
		}
		const auto flexPool = std::max(1, avail - fixedUsed);
		auto x = 0;
		auto maxH = 0;
		std::vector<int> xs;
		xs.reserve(_items.size());
		for (auto i = 0; i < count; ++i) {
			const auto &item = _items[i];
			auto w = 0;
			if (item.stretch > 0) {
				w = (i + 1 == count)
					? std::max(1, newWidth - x)
					: std::max(1, (flexPool * item.stretch) / std::max(1, stretchSum));
				item.widget->resizeToWidth(w);
			} else {
				w = std::min(item.widget->width(), std::max(1, newWidth - x));
				item.widget->resizeToWidth(w);
			}
			maxH = std::max(maxH, item.widget->height());
			xs.push_back(x);
			x += item.widget->width() + gap;
		}
		for (auto i = 0; i < count; ++i) {
			const auto &item = _items[i];
			const auto dy = (maxH - item.widget->height()) / 2;
			item.widget->moveToLeft(xs[i], dy, newWidth);
		}
		_inResize = false;
		return maxH;
	}

private:
	struct Item {
		object_ptr<Ui::RpWidget> owned;
		not_null<Ui::RpWidget*> widget;
		int stretch = 0;
	};
	std::vector<Item> _items;
	bool _inResize = false;
};

struct MetricItem {
	QString label;
	QString value;
	QString copyValue;
	Fn<void()> onClick;
	bool fullWidth = false;
};

class MetricTile final : public Ui::AbstractButton {
public:
	MetricTile(QWidget *parent, const MetricItem &item)
	: AbstractButton(parent) {
		_layout = Ui::CreateChild<Ui::VerticalLayout>(this);
		const auto lbl = _layout->add(
			object_ptr<Ui::FlatLabel>(
				_layout,
				rpl::single(item.label),
				st::luxuryFunStatMetaLabel));
		lbl->setAttribute(Qt::WA_TransparentForMouseEvents);

		const auto val = _layout->add(
			object_ptr<Ui::FlatLabel>(
				_layout,
				rpl::single(item.value),
				st::luxuryFunStatBodyLabel));
		val->setBreakEverywhere(true);
		val->setAttribute(Qt::WA_TransparentForMouseEvents);
	}

protected:
	int resizeGetHeight(int newWidth) override {
		if (newWidth <= 0) {
			return height();
		}
		const auto &pad = st::luxuryFunStatTilePadding;
		const auto innerW = std::max(1, newWidth - pad.left() - pad.right());
		_layout->resizeToWidth(innerW);
		_layout->moveToLeft(pad.left(), pad.top());
		return pad.top() + _layout->height() + pad.bottom();
	}

	void onStateChanged(State was, StateChangeSource source) override {
		AbstractButton::onStateChanged(was, source);
		update();
	}

	void paintEvent(QPaintEvent *e) override {
		auto p = Painter(this);
		auto hq = PainterHighQualityEnabler(p);
		const auto bg = isOver()
			? st::windowBgOver->c
			: AlphaColor(st::windowBgOver->c, 0.52);
		const auto inset = st::luxuryFunStatCardBorderWidth / 2.;
		const auto r = QRectF(
			inset,
			inset,
			width() - st::luxuryFunStatCardBorderWidth,
			height() - st::luxuryFunStatCardBorderWidth);
		p.setPen(QPen(st::shadowFg, st::luxuryFunStatCardBorderWidth));
		p.setBrush(bg);
		p.drawRoundedRect(
			r,
			st::luxuryFunStatTileRadius,
			st::luxuryFunStatTileRadius);
	}

private:
	Ui::VerticalLayout *_layout = nullptr;
};

class MetricGrid final : public Ui::RpWidget {
public:
	MetricGrid(
		QWidget *parent,
		QPointer<Ui::GenericBox> boxWeak,
		std::vector<MetricItem> items)
	: RpWidget(parent) {
		for (const auto &item : items) {
			if (item.value.isEmpty()) {
				continue;
			}
			const auto tile = Ui::CreateChild<MetricTile>(this, item);
			if (item.onClick) {
				tile->setClickedCallback(item.onClick);
			} else {
				const auto copy = item.copyValue.isEmpty() ? item.value : item.copyValue;
				tile->setClickedCallback([boxWeak, copy] {
					if (!copy.isEmpty() && boxWeak) {
						QGuiApplication::clipboard()->setText(copy);
						boxWeak->showToast(tr::lng_text_copied(tr::now));
					}
				});
			}
			_tiles.push_back({ tile, item.fullWidth });
		}
	}

	[[nodiscard]] bool empty() const {
		return _tiles.empty();
	}

protected:
	int resizeGetHeight(int newWidth) override {
		if (newWidth <= 0 || _tiles.empty()) {
			return 0;
		}
		const auto gap = st::luxuryFunStatTileGap;
		const auto colW = std::max(1, (newWidth - gap) / 2);
		const auto count = int(_tiles.size());
		auto y = 0;
		auto i = 0;
		while (i < count) {
			if (_tiles[i].fullWidth) {
				_tiles[i].tile->resizeToWidth(newWidth);
				_tiles[i].tile->moveToLeft(0, y, newWidth);
				y += _tiles[i].tile->height() + gap;
				++i;
				continue;
			}
			const auto hasPair = (i + 1 < count) && !_tiles[i + 1].fullWidth;
			if (!hasPair) {
				_tiles[i].tile->resizeToWidth(newWidth);
				_tiles[i].tile->moveToLeft(0, y, newWidth);
				y += _tiles[i].tile->height() + gap;
				++i;
			} else {
				_tiles[i].tile->resizeToWidth(colW);
				_tiles[i + 1].tile->resizeToWidth(newWidth - colW - gap);
				const auto rowH = std::max(
					_tiles[i].tile->height(),
					_tiles[i + 1].tile->height());
				_tiles[i].tile->resize(colW, rowH);
				_tiles[i + 1].tile->resize(newWidth - colW - gap, rowH);
				_tiles[i].tile->moveToLeft(0, y, newWidth);
				_tiles[i + 1].tile->moveToLeft(colW + gap, y, newWidth);
				y += rowH + gap;
				i += 2;
			}
		}
		return std::max(0, y - gap);
	}

private:
	struct Entry {
		MetricTile *tile = nullptr;
		bool fullWidth = false;
	};
	std::vector<Entry> _tiles;
};

void AddMetricGrid(
		not_null<Ui::GenericBox*> box,
		not_null<Ui::VerticalLayout*> container,
		std::vector<MetricItem> items) {
	const auto boxWeak = QPointer<Ui::GenericBox>(box);
	auto grid = object_ptr<MetricGrid>(container, boxWeak, std::move(items));
	if (grid->empty()) {
		return;
	}
	container->add(
		std::move(grid),
		st::luxuryFunStatControlsPadding,
		style::al_justify);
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
		top->setBreakEverywhere(true);
		top->setAttribute(Qt::WA_TransparentForMouseEvents);
		if (!secondary.isEmpty()) {
			const auto sub = layout->add(
				object_ptr<Ui::FlatLabel>(
					layout,
					rpl::single(secondary),
					st::luxuryFunStatMetaLabel),
				style::margins(0, st::luxuryFunStatCardRowSkip / 2, 0, 0));
			sub->setBreakEverywhere(true);
			sub->setAttribute(Qt::WA_TransparentForMouseEvents);
		}
		if (!trailing.isEmpty()) {
			const auto meta = layout->add(
				object_ptr<Ui::FlatLabel>(
					layout,
					rpl::single(trailing),
					st::luxuryFunStatMetaLabel),
				style::margins(0, st::luxuryFunStatCardRowSkip / 2, 0, 0));
			meta->setBreakEverywhere(true);
			meta->setAttribute(Qt::WA_TransparentForMouseEvents);
		}
		_layout = layout;
	}

protected:
	int resizeGetHeight(int newWidth) override {
		if (newWidth <= 0) {
			return height();
		}
		const auto &pad = st::luxuryFunStatRowPadding;
		const auto innerW = std::max(1, newWidth - pad.left() - pad.right());
		_layout->resizeToWidth(innerW);
		_layout->moveToLeft(pad.left(), pad.top());
		return pad.top() + _layout->height() + pad.bottom();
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
			isOver() ? 0.9 : 0.45);
		p.setPen(QPen(st::shadowFg, st::luxuryFunStatCardBorderWidth));
		p.setBrush(bg);
		p.drawRoundedRect(
			r.adjusted(0, 0, -1, -1),
			st::luxuryFunStatRowRadius,
			st::luxuryFunStatRowRadius);
	}

private:
	Ui::VerticalLayout *_layout = nullptr;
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
		st::luxuryFunStatRowMargin,
		style::al_justify);
	const auto boxWeak = QPointer<Ui::GenericBox>(box);
	btn->setClickedCallback([=] {
		if (!copyValue.isEmpty() && boxWeak) {
			QGuiApplication::clipboard()->setText(copyValue);
			boxWeak->showToast(tr::lng_text_copied(tr::now));
		}
	});
}

[[nodiscard]] QString FormatBalancePrimary(const BalanceSnapshot &snap) {
	if (snap.syncing) {
		return tr::luxury_FunStatBalanceSyncing(tr::now);
	}
	if (!snap.amount) {
		return tr::luxury_FunStatBalanceUnknown(tr::now);
	}
	return tr::luxury_FunStatBalanceValue(
		tr::now,
		lt_amount,
		QString::number(*snap.amount, 'f', 2));
}

[[nodiscard]] QString FormatBalanceDetails(const BalanceSnapshot &snap) {
	auto parts = QStringList();
	if (snap.lastCost && *snap.lastCost > 0.0001) {
		parts.push_back(tr::luxury_FunStatBalanceLastCost(
			tr::now,
			lt_cost,
			QString::number(*snap.lastCost, 'f', 2)));
	}
	if (snap.updatedAtMs > 0) {
		parts.push_back(tr::luxury_FunStatLoadedAt(
			tr::now,
			lt_date,
			FmtTimeMs(snap.updatedAtMs)));
	}
	return parts.join(u" • "_q);
}

class HeaderBanner final : public Ui::RpWidget {
public:
	HeaderBanner(
		QWidget *parent,
		QPointer<Ui::GenericBox> boxWeak,
		int64_t peerId,
		const QString &subtitleExtra)
	: RpWidget(parent) {
		const auto layout = Ui::CreateChild<Ui::VerticalLayout>(this);

		const auto topRow = layout->add(
			object_ptr<HorizontalSplit>(layout),
			style::margins(),
			style::al_justify);

		Ui::FlatLabel *balPrimary = nullptr;
		if (peerId != 0) {
			const auto idText = u"ID: %1"_q.arg(peerId);
			const auto idBtn = topRow->add(
				object_ptr<FunStatButton>(
					topRow,
					subtitleExtra.isEmpty()
						? idText
						: u"%1 • %2"_q.arg(idText, subtitleExtra),
					ButtonTone::Neutral,
					ButtonSize::Compact),
				1);
			idBtn->setClickedCallback([boxWeak, id = QString::number(peerId)] {
				QGuiApplication::clipboard()->setText(id);
				if (boxWeak) {
					boxWeak->showToast(tr::lng_text_copied(tr::now));
				}
			});
		} else {
			balPrimary = topRow->add(
				object_ptr<Ui::FlatLabel>(
					topRow,
					rpl::single(FormatBalancePrimary(Client::Instance().balanceSnapshot())),
					st::luxuryFunStatTitleLabel),
				1);
		}

		const auto refreshBtn = topRow->add(
			object_ptr<FunStatButton>(
				topRow,
				tr::luxury_FunStatBalanceRefresh(tr::now),
				ButtonTone::Neutral,
				ButtonSize::Compact));
		refreshBtn->setClickedCallback([=] {
			Client::Instance().refreshBalance(nullptr);
		});

		if (!balPrimary) {
			balPrimary = layout->add(
				object_ptr<Ui::FlatLabel>(
					layout,
					rpl::single(FormatBalancePrimary(Client::Instance().balanceSnapshot())),
					st::luxuryFunStatTitleLabel),
				style::margins(0, st::luxuryFunStatCardRowSkip, 0, 0));
		}

		const auto balDetails = layout->add(
			object_ptr<Ui::FlatLabel>(
				layout,
				rpl::single(FormatBalanceDetails(Client::Instance().balanceSnapshot())),
				st::luxuryFunStatMetaLabel),
			style::margins(0, st::luxuryFunStatCardRowSkip / 2, 0, 0));

		const auto applyBalance = [=](const BalanceSnapshot &snap) {
			balPrimary->setText(FormatBalancePrimary(snap));
			const auto det = FormatBalanceDetails(snap);
			balDetails->setText(det);
			balDetails->setVisible(!det.isEmpty());
		};
		applyBalance(Client::Instance().balanceSnapshot());

		Client::Instance().balanceSnapshotValue(
		) | rpl::on_next(applyBalance, balPrimary->lifetime());

		layout->heightValue(
		) | rpl::skip(1) | rpl::on_next([=] {
			if (width() > 0 && !_inResize) {
				resize(width(), resizeGetHeight(width()));
			}
		}, lifetime());

		_layout = layout;
	}

protected:
	int resizeGetHeight(int newWidth) override {
		if (newWidth <= 0) {
			return height();
		}
		_inResize = true;
		const auto &pad = st::luxuryFunStatRowPadding;
		const auto innerW = std::max(1, newWidth - pad.left() - pad.right());
		_layout->resizeToWidth(innerW);
		_layout->moveToLeft(pad.left(), pad.top());
		const auto h = pad.top() + _layout->height() + pad.bottom();
		_inResize = false;
		return h;
	}

	void paintEvent(QPaintEvent *e) override {
		auto p = Painter(this);
		auto hq = PainterHighQualityEnabler(p);
		const auto inset = st::luxuryFunStatCardBorderWidth / 2.;
		const auto r = QRectF(
			inset,
			inset,
			width() - st::luxuryFunStatCardBorderWidth,
			height() - st::luxuryFunStatCardBorderWidth);
		p.setPen(QPen(st::shadowFg, st::luxuryFunStatCardBorderWidth));
		p.setBrush(AlphaColor(st::windowBgOver->c, 0.5));
		p.drawRoundedRect(
			r,
			st::luxuryFunStatRowRadius,
			st::luxuryFunStatRowRadius);
	}

private:
	Ui::VerticalLayout *_layout = nullptr;
	bool _inResize = false;
};

void AddHeaderBanner(
		not_null<Ui::GenericBox*> box,
		not_null<Ui::VerticalLayout*> container,
		int64_t peerId,
		const QString &subtitleExtra = QString()) {
	container->add(
		object_ptr<HeaderBanner>(
			container,
			QPointer<Ui::GenericBox>(box),
			peerId,
			subtitleExtra),
		st::luxuryFunStatControlsPadding,
		style::al_justify);
}

void AddFreshnessStrip(
		not_null<Ui::VerticalLayout*> container,
		int64_t fetchedAtMs,
		bool fromCache,
		const QString &extraCount,
		const QString &refreshLabel,
		Fn<void()> onRefresh) {
	auto statusParts = QStringList();
	if (fetchedAtMs > 0) {
		statusParts.push_back(fromCache
			? tr::luxury_FunStatCachedAt(tr::now, lt_date, FmtDateTimeMs(fetchedAtMs))
			: tr::luxury_FunStatLoadedAt(tr::now, lt_date, FmtDateTimeMs(fetchedAtMs)));
	}
	if (!extraCount.isEmpty()) {
		statusParts.push_back(extraCount);
	}
	const auto hasButton = onRefresh && !refreshLabel.isEmpty();
	if (statusParts.isEmpty() && !hasButton) {
		return;
	}

	const auto row = container->add(
		object_ptr<HorizontalSplit>(container),
		st::luxuryFunStatControlsPadding,
		style::al_justify);

	row->add(
		object_ptr<Ui::FlatLabel>(
			row,
			rpl::single(statusParts.join(u" • "_q)),
			st::luxuryFunStatMetaLabel),
		1);

	if (hasButton) {
		const auto btn = row->add(
			object_ptr<FunStatButton>(
				row,
				refreshLabel,
				ButtonTone::Neutral,
				ButtonSize::Compact));
		btn->setClickedCallback(std::move(onRefresh));
	}
}

void AddPaidPrompt(
		not_null<Ui::VerticalLayout*> container,
		const QString &buttonLabel,
		double cost,
		Fn<void()> onClick) {
	const auto btn = container->add(
		object_ptr<FunStatButton>(
			container,
			buttonLabel,
			ButtonTone::Accent,
			ButtonSize::Action),
		st::luxuryFunStatControlsPadding,
		style::al_justify);
	btn->setClickedCallback(std::move(onClick));

	if (cost > 0.) {
		if (const auto bal = Client::Instance().lastBalance(); bal && *bal < cost) {
			container->add(
				object_ptr<Ui::FlatLabel>(
					container,
					rpl::single(tr::luxury_FunStatLowBalanceHint(
						tr::now,
						lt_cost,
						QString::number(cost, 'g', 4))),
					st::luxuryFunStatMetaLabel),
				st::luxuryFunStatRowMargin);
		}
	}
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
			object_ptr<FunStatButton>(
				body,
				tr::luxury_FunStatOpenSettings(tr::now),
				ButtonTone::Accent,
				ButtonSize::Action),
			st::luxuryFunStatControlsPadding,
			style::al_justify);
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

void AddPaginationRow(
		not_null<Ui::VerticalLayout*> container,
		int currentPage,
		int totalPages,
		int64_t totalCount,
		bool canPrev,
		bool canNext,
		Fn<void(int)> goPage) {
	if (!canPrev && !canNext) {
		return;
	}
	const auto row = container->add(
		object_ptr<HorizontalSplit>(container),
		st::luxuryFunStatControlsPadding,
		style::al_justify);
	const auto prevBtn = row->add(
		object_ptr<FunStatButton>(
			row,
			tr::luxury_FunStatPrevPage(tr::now),
			ButtonTone::Neutral,
			ButtonSize::Compact),
		1);
	prevBtn->setDisabled(!canPrev);
	prevBtn->setClickedCallback([=] {
		if (canPrev) {
			goPage(currentPage - 1);
		}
	});

	const auto summary = (totalCount > 0 || totalPages > 1)
		? u"%1 / %2 (%3)"_q
			.arg(currentPage)
			.arg(std::max(1, totalPages))
			.arg(FmtCount(totalCount))
		: QString::number(currentPage);
	row->add(
		object_ptr<Ui::FlatLabel>(
			row,
			rpl::single(summary),
			st::luxuryFunStatMetaLabel));

	const auto nextBtn = row->add(
		object_ptr<FunStatButton>(
			row,
			tr::luxury_FunStatNextPage(tr::now),
			ButtonTone::Neutral,
			ButtonSize::Compact),
		1);
	nextBtn->setDisabled(!canNext);
	nextBtn->setClickedCallback([=] {
		if (canNext) {
			goPage(currentPage + 1);
		}
	});
}

enum class UserTab : size_t {
	Overview = 0,
	Names,
	Usernames,
	Groups,
	Messages,
	Gifts,
	Stickers,
	CommonGroups,
};

constexpr size_t kUserTabCount = 8;

template <typename T>
struct CachedSlice {
	std::optional<T> data;
	int64_t fetchedAtMs = 0;
	bool fromCache = false;

	void assign(ApiResult<T> &&res) {
		data = std::move(res.data);
		fetchedAtMs = res.meta.fetchedAtMs;
		fromCache = res.meta.fromCache;
	}
};

struct UserBoxState {
	int64_t userId = 0;
	UserTab tab = UserTab::Overview;
	CachedSlice<UserStatsMin> min;
	CachedSlice<UserReputation> rep;
	CachedSlice<UserStatsFull> full;
	CachedSlice<std::vector<HistoryEntry>> names;
	CachedSlice<std::vector<HistoryEntry>> usernames;
	CachedSlice<UsernameUsageInfo> lastUsernameUsage;
	QString lastCheckedUsername;
	CachedSlice<std::vector<UserGroupEntry>> groups;
	CachedSlice<PagedMessages> messages;
	CachedSlice<std::vector<GiftRelationEntry>> gifts;
	CachedSlice<std::vector<StickerPackEntry>> stickers;
	CachedSlice<std::vector<CommonGroupStatEntry>> commonGroups;

	QString msgQuery;
	std::optional<int64_t> msgGroupId;
	QString msgGroupTitle;
	int msgPage = 1;
	int giftsPage = 1;

	QString namesFilter;
	QString groupsFilter;
	int groupsLimit = kListBatchSize;
	QString stickersFilter;
	QString commonFilter;

	std::array<bool, kUserTabCount> loadingTabs{};
	bool loadingUsage = false;
	std::array<QString, kUserTabCount> tabErrors;
	std::array<int, kUserTabCount> tabErrorStatuses{};

	uint64_t messagesSeq = 0;
	uint64_t giftsSeq = 0;
	uint64_t usageSeq = 0;

	QPointer<Ui::VerticalLayout> tabBarHost;
	QPointer<Ui::RpWidget> tabGrid;
	QPointer<Ui::VerticalLayout> contentHost;
	QPointer<Ui::VerticalLayout> body;

	[[nodiscard]] bool isTabBusy(UserTab t) const {
		return loadingTabs[size_t(t)] || (t == UserTab::Usernames && loadingUsage);
	}
	void setTabBusy(UserTab t, bool busy) {
		loadingTabs[size_t(t)] = busy;
	}
	void setTabError(UserTab t, const QString &err, int status) {
		tabErrors[size_t(t)] = err;
		tabErrorStatuses[size_t(t)] = status;
	}
};

void PopulateUserCacheFromDisk(const std::shared_ptr<UserBoxState> &state) {
	auto &client = Client::Instance();
	const auto id = state->userId;
	if (!state->min.data || state->min.fetchedAtMs == 0) {
		if (auto r = client.peekUserStatsMin(id)) {
			state->min.assign(std::move(*r));
		}
	}
	if (!state->rep.data || state->rep.fetchedAtMs == 0) {
		if (auto r = client.peekUserReputation(id)) {
			state->rep.assign(std::move(*r));
		}
	}
	if (!state->full.data) {
		if (auto r = client.peekUserStatsFull(id)) {
			state->full.assign(std::move(*r));
		}
	}
	if (!state->min.data && state->full.data) {
		state->min.data = state->full.data->min;
		state->min.fetchedAtMs = state->full.fetchedAtMs;
		state->min.fromCache = true;
	}
	if (!state->names.data) {
		if (auto r = client.peekUserNames(id)) {
			state->names.assign(std::move(*r));
		}
	}
	if (!state->usernames.data) {
		if (auto r = client.peekUserUsernames(id)) {
			state->usernames.assign(std::move(*r));
		}
	}
	if (!state->groups.data) {
		if (auto r = client.peekUserGroups(id)) {
			state->groups.assign(std::move(*r));
		}
	}
	if (!state->gifts.data) {
		if (auto r = client.peekUserGiftsRelation(id, state->giftsPage, kDefaultPageSize)) {
			state->gifts.assign(std::move(*r));
		}
	}
	if (!state->stickers.data) {
		if (auto r = client.peekUserStickers(id)) {
			state->stickers.assign(std::move(*r));
		}
	}
	if (!state->commonGroups.data) {
		if (auto r = client.peekUserCommonGroupsStat(id)) {
			state->commonGroups.assign(std::move(*r));
		}
	}
	if (!state->messages.data) {
		if (auto r = client.peekUserMessages(
				id,
				state->msgGroupId,
				state->msgQuery,
				state->msgPage,
				kDefaultPageSize)) {
			state->messages.assign(std::move(*r));
		}
	}
}

void BuildUserTabBody(
	not_null<Ui::GenericBox*> box,
	base::weak_ptr<Window::SessionController> controllerWeak,
	const std::shared_ptr<UserBoxState> &state);

void RebuildTabBar(
	QPointer<Ui::GenericBox> boxWeak,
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
	BuildUserTabBody(box, controllerWeak, state);
}

void ScheduleRefreshUserTabBody(
		QPointer<Ui::GenericBox> boxWeak,
		base::weak_ptr<Window::SessionController> controllerWeak,
		const std::shared_ptr<UserBoxState> &state,
		UserTab onlyIfTab = UserTab::Overview,
		bool checkTab = false) {
	if (!boxWeak) {
		return;
	}
	Ui::PostponeCall(boxWeak, [=] {
		if (!boxWeak) {
			return;
		}
		RebuildTabBar(boxWeak, controllerWeak, state);
		if (!checkTab || state->tab == onlyIfTab) {
			RefreshUserTabBodyNow(boxWeak, controllerWeak, state);
		}
	});
}

[[nodiscard]] QString TabShortTitle(UserTab tab) {
	const auto stripCost = [](const QString &s) {
		return s.split(u" ("_q).first();
	};
	switch (tab) {
	case UserTab::Overview: return tr::luxury_FunStatTabOverview(tr::now);
	case UserTab::Names: return stripCost(tr::luxury_FunStatTabNames(tr::now));
	case UserTab::Usernames: return stripCost(tr::luxury_FunStatTabUsernames(tr::now));
	case UserTab::Groups: return stripCost(tr::luxury_FunStatTabGroups(tr::now));
	case UserTab::Messages: return stripCost(tr::luxury_FunStatTabMessages(tr::now));
	case UserTab::Gifts: return stripCost(tr::luxury_FunStatTabGifts(tr::now));
	case UserTab::Stickers: return stripCost(tr::luxury_FunStatTabStickers(tr::now));
	case UserTab::CommonGroups: return stripCost(tr::luxury_FunStatTabCommonGroups(tr::now));
	}
	return QString();
}

[[nodiscard]] QString TabLabelText(
		UserTab tab,
		const std::shared_ptr<UserBoxState> &state) {
	const auto title = TabShortTitle(tab);
	const auto busy = state->isTabBusy(tab);
	const auto prefix = busy ? u"⏳ "_q : u"✓ "_q;
	switch (tab) {
	case UserTab::Overview:
		return (state->full.data || busy) ? (prefix + title) : title;
	case UserTab::Names:
		return state->names.data
			? u"%1%2 (%3)"_q.arg(prefix, title).arg(state->names.data->size())
			: (busy ? (prefix + title) : tr::luxury_FunStatTabNames(tr::now));
	case UserTab::Usernames:
		return state->usernames.data
			? u"%1%2 (%3)"_q.arg(prefix, title).arg(state->usernames.data->size())
			: (busy ? (prefix + title) : tr::luxury_FunStatTabUsernames(tr::now));
	case UserTab::Groups:
		return state->groups.data
			? u"%1%2 (%3)"_q.arg(prefix, title).arg(state->groups.data->size())
			: (busy ? (prefix + title) : tr::luxury_FunStatTabGroups(tr::now));
	case UserTab::Messages:
		return state->messages.data
			? u"%1%2 (%3)"_q.arg(prefix, title, FmtCount(state->messages.data->paging.total))
			: (busy ? (prefix + title) : tr::luxury_FunStatTabMessages(tr::now));
	case UserTab::Gifts:
		return state->gifts.data
			? u"%1%2 (%3)"_q.arg(prefix, title).arg(state->gifts.data->size())
			: (busy ? (prefix + title) : tr::luxury_FunStatTabGifts(tr::now));
	case UserTab::Stickers:
		return state->stickers.data
			? u"%1%2 (%3)"_q.arg(prefix, title).arg(state->stickers.data->size())
			: (busy ? (prefix + title) : tr::luxury_FunStatTabStickers(tr::now));
	case UserTab::CommonGroups:
		return state->commonGroups.data
			? u"%1%2 (%3)"_q.arg(prefix, title).arg(state->commonGroups.data->size())
			: (busy ? (prefix + title) : tr::luxury_FunStatTabCommonGroups(tr::now));
	}
	return QString();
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
	constexpr std::array<UserTab, kUserTabCount> tabs = {{
		UserTab::Overview,
		UserTab::Names,
		UserTab::Usernames,
		UserTab::Groups,
		UserTab::Messages,
		UserTab::Gifts,
		UserTab::Stickers,
		UserTab::CommonGroups,
	}};

	class TabGrid final : public Ui::RpWidget {
	public:
		explicit TabGrid(QWidget *parent) : RpWidget(parent) {}
		std::vector<FunStatButton*> buttons;

	protected:
		int resizeGetHeight(int newWidth) override {
			if (newWidth <= 0 || buttons.empty()) {
				return 0;
			}
			const auto gap = st::luxuryFunStatCardRowSkip;
			const auto rowH = st::luxuryFunStatPillHeight;
			const auto colW = std::max(
				1,
				(newWidth - gap * (kTabsPerRow - 1)) / kTabsPerRow);
			const auto rows = (int(buttons.size()) + kTabsPerRow - 1) / kTabsPerRow;
			for (auto i = 0; i < int(buttons.size()); ++i) {
				const auto r = i / kTabsPerRow;
				const auto c = i % kTabsPerRow;
				const auto x = c * (colW + gap);
				const auto y = r * (rowH + gap);
				const auto w = (c + 1 == kTabsPerRow)
					? std::max(1, newWidth - x)
					: colW;
				buttons[i]->setGeometry(x, y, w, rowH);
			}
			return rows * rowH + std::max(0, rows - 1) * gap;
		}
	};

	const auto grid = state->tabBarHost->add(
		object_ptr<TabGrid>(state->tabBarHost),
		st::luxuryFunStatControlsPadding,
		style::al_justify);
	state->tabGrid = grid;

	for (const auto tab : tabs) {
		const auto active = (state->tab == tab);
		const auto btn = Ui::CreateChild<FunStatButton>(
			grid,
			TabLabelText(tab, state),
			active ? ButtonTone::Accent : ButtonTone::Neutral,
			ButtonSize::Compact);
		btn->setIsPageTab(true);
		btn->setSelected(active);
		btn->setClickedCallback([=] {
			if (state->tab == tab) {
				return;
			}
			state->tab = tab;
			if (boxWeak) {
				boxWeak->scrollToY(0);
			}
			ScheduleRefreshUserTabBody(boxWeak, controllerWeak, state);
		});
		grid->buttons.push_back(btn);
	}
	if (const auto w = state->tabBarHost->width()
			- st::luxuryFunStatControlsPadding.left()
			- st::luxuryFunStatControlsPadding.right(); w > 0) {
		grid->resizeToWidth(w);
	}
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
	const auto tabIdx = size_t(state->tab);
	const auto scheduleTabRefresh = [=](UserTab t) {
		ScheduleRefreshUserTabBody(boxWeak, controllerWeak, state, t, true);
	};

	if (state->isTabBusy(state->tab)) {
		body->add(
			object_ptr<Ui::FlatLabel>(
				body,
				tr::luxury_FunStatLoading(),
				st::luxuryFunStatMetaLabel),
			st::luxuryFunStatControlsPadding);
		return;
	}
	if (!state->tabErrors[tabIdx].isEmpty()) {
		AddAuthShortcutIfNeeded(
			boxWeak,
			controllerWeak,
			body,
			state->tabErrorStatuses[tabIdx],
			state->tabErrors[tabIdx]);
		state->tabErrors[tabIdx].clear();
		state->tabErrorStatuses[tabIdx] = 0;
	}

	switch (state->tab) {
	case UserTab::Overview: {
		if (state->min.data) {
			AddFreshnessStrip(
				body,
				state->min.fetchedAtMs,
				state->min.fromCache,
				QString(),
				tr::luxury_FunStatRefreshFree(tr::now),
				[=] {
					state->setTabBusy(UserTab::Overview, true);
					scheduleTabRefresh(UserTab::Overview);
					Client::Instance().fetchUserStatsMin(
						state->userId,
						[=](ApiResult<UserStatsMin> res) {
							state->setTabBusy(UserTab::Overview, false);
							if (res.ok) {
								state->min.assign(std::move(res));
								state->setTabError(UserTab::Overview, QString(), 0);
							} else {
								state->setTabError(
									UserTab::Overview,
									FmtError(res.meta, res.httpStatus),
									res.httpStatus);
							}
							scheduleTabRefresh(UserTab::Overview);
						},
						true);
				});

			const auto &m = *state->min.data;
			const auto statusVal = m.isBot
				? tr::luxury_FunStatStatusBot(tr::now)
				: (m.isActive
					? tr::luxury_FunStatStatusActive(tr::now)
					: tr::luxury_FunStatStatusInactive(tr::now));
			std::vector<MetricItem> items = {
				{
					tr::luxury_FunStatMessagesLabel(tr::now),
					FmtCount(m.totalMsgCount),
					QString::number(m.totalMsgCount),
				},
				{
					tr::luxury_FunStatGroupsLabel(tr::now),
					u"%1 (%2 %3)"_q
						.arg(FmtCount(m.totalGroups))
						.arg(tr::luxury_FunStatAdminIn(tr::now))
						.arg(FmtCount(m.admInGroups)),
					QString::number(m.totalGroups),
				},
				{
					tr::luxury_FunStatActivityLabel(tr::now),
					u"%1 – %2"_q.arg(FmtDate(m.firstMsgDate), FmtDate(m.lastMsgDate)),
				},
				{
					tr::luxury_FunStatHistoryCountsLabel(tr::now),
					u"%1 / %2"_q.arg(FmtCount(m.namesCount), FmtCount(m.usernamesCount)),
				},
				{
					tr::luxury_FunStatStatusLabel(tr::now),
					statusVal,
				},
			};
			if (state->rep.data) {
				const auto &r = *state->rep.data;
				items.push_back({
					tr::luxury_FunStatReputationLabel(tr::now),
					u"%1 (%2: %3, +%4/−%5)"_q
						.arg(r.reputationName.empty() ? u"—"_q : QStr(r.reputationName))
						.arg(QString::number(r.bayesianAverage, 'f', 2))
						.arg(FmtCount(r.numVotes))
						.arg(FmtCount(r.positiveCount))
						.arg(FmtCount(r.negativeCount)),
				});
			}
			AddMetricGrid(box, body, std::move(items));
		} else {
			body->add(
				object_ptr<Ui::FlatLabel>(
					body,
					tr::luxury_FunStatNoSummary(),
					st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			if (state->rep.data) {
				const auto &r = *state->rep.data;
				AddMetricGrid(box, body, {{
					tr::luxury_FunStatReputationLabel(tr::now),
					u"%1 (%2: %3, +%4/−%5)"_q
						.arg(r.reputationName.empty() ? u"—"_q : QStr(r.reputationName))
						.arg(QString::number(r.bayesianAverage, 'f', 2))
						.arg(FmtCount(r.numVotes))
						.arg(FmtCount(r.positiveCount))
						.arg(FmtCount(r.negativeCount)),
				}});
			}
		}

		// Cached overview snapshot summary with one-click tab jumps.
		{
			std::vector<MetricItem> cachedItems;
			const auto addCacheChip = [&](UserTab t, const auto &slice) {
				if (slice.data && slice.fetchedAtMs > 0) {
					cachedItems.push_back({
						TabShortTitle(t),
						FmtDateTimeMs(slice.fetchedAtMs),
						QString(),
						[=] {
							if (state->tab != t) {
								state->tab = t;
								if (boxWeak) {
									boxWeak->scrollToY(0);
								}
								ScheduleRefreshUserTabBody(boxWeak, controllerWeak, state);
							}
						},
					});
				}
			};
			addCacheChip(UserTab::Overview, state->full);
			addCacheChip(UserTab::Names, state->names);
			addCacheChip(UserTab::Usernames, state->usernames);
			addCacheChip(UserTab::Groups, state->groups);
			addCacheChip(UserTab::Stickers, state->stickers);
			addCacheChip(UserTab::CommonGroups, state->commonGroups);
			addCacheChip(UserTab::Gifts, state->gifts);
			if (!cachedItems.empty()) {
				body->add(
					object_ptr<Ui::FlatLabel>(
						body,
						rpl::single(Ui::Text::Bold(tr::luxury_FunStatCachedSections(tr::now))),
						st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
				AddMetricGrid(box, body, std::move(cachedItems));
			}
		}

		const auto fetchFull = [=](bool force) {
			state->setTabBusy(UserTab::Overview, true);
			scheduleTabRefresh(UserTab::Overview);
			Client::Instance().fetchUserStatsFull(
				state->userId,
				[=](ApiResult<UserStatsFull> res) {
					state->setTabBusy(UserTab::Overview, false);
					if (res.ok) {
						state->full.assign(std::move(res));
						state->min.data = state->full.data->min;
						state->min.fetchedAtMs = state->full.fetchedAtMs;
						state->setTabError(UserTab::Overview, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Overview,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Overview);
				},
				force);
		};

		if (state->full.data) {
			AddFreshnessStrip(
				body,
				state->full.fetchedAtMs,
				state->full.fromCache,
				QString(),
				tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"1"_q),
				[=] { fetchFull(true); });

			const auto &f = *state->full.data;
			std::vector<MetricItem> fullItems = {
				{ tr::luxury_FunStatLangLabel(tr::now), QStr(f.langCode) },
				{ tr::luxury_FunStatUniqueLabel(tr::now), FmtPercent(f.uniquePercent) },
				{ tr::luxury_FunStatRepliesLabel(tr::now), FmtPercent(f.replyPercent) },
				{ tr::luxury_FunStatMediaLabel(tr::now), FmtPercent(f.mediaPercent) },
				{ tr::luxury_FunStatLinksLabel(tr::now), FmtPercent(f.linkPercent) },
				{
					tr::luxury_FunStatVoiceCirclesLabel(tr::now),
					u"%1 / %2"_q.arg(FmtCount(f.voiceCount), FmtCount(f.circleCount)),
				},
				{
					tr::luxury_FunStatStarsGiftsLabel(tr::now),
					u"%1 (lvl %2) / %3"_q
						.arg(QString::number(f.starsVal, 'f', 0))
						.arg(f.starsLevel)
						.arg(FmtCount(f.giftCount)),
				},
			};
			if (f.personalChannelId > 0) {
				fullItems.push_back({
					tr::luxury_FunStatPersonalChannelLabel(tr::now),
					QString::number(f.personalChannelId),
					QString::number(f.personalChannelId),
				});
			}
			if (f.birthDay > 0 && f.birthMonth > 0) {
				const auto bday = (f.birthYear > 0)
					? u"%1.%2.%3"_q.arg(f.birthDay, 2, 10, QChar('0'))
						.arg(f.birthMonth, 2, 10, QChar('0'))
						.arg(f.birthYear)
					: u"%1.%2"_q.arg(f.birthDay, 2, 10, QChar('0'))
						.arg(f.birthMonth, 2, 10, QChar('0'));
				fullItems.push_back({ tr::luxury_FunStatBirthdayLabel(tr::now), bday });
			}
			if (f.favoriteChat && !f.favoriteChat->title.empty()) {
				const auto favTitle = QStr(f.favoriteChat->title);
				const auto favVal = f.favoriteChat->username.empty()
					? favTitle
					: u"%1 (@%2)"_q.arg(favTitle, QStr(f.favoriteChat->username));
				const auto favCopy = !f.favoriteChat->username.empty()
					? (u"@"_q + QStr(f.favoriteChat->username))
					: QString::number(f.favoriteChat->id);
				fullItems.push_back({
					tr::luxury_FunStatFavoriteChatLabel(tr::now),
					favVal,
					favCopy,
					nullptr,
					true,
				});
			}
			if (!f.about.empty()) {
				fullItems.push_back({
					tr::luxury_FunStatAboutLabel(tr::now),
					QStr(f.about),
					QString(),
					nullptr,
					true,
				});
			}
			if (!f.mediaUsageSummary.empty()) {
				fullItems.push_back({
					tr::luxury_FunStatMediaUsageLabel(tr::now),
					QStr(f.mediaUsageSummary),
					QString(),
					nullptr,
					true,
				});
			}
			AddMetricGrid(box, body, std::move(fullItems));
		} else {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadFullStats(tr::now),
				1.0,
				[=] { fetchFull(false); });
		}
	} break;

	case UserTab::Names: {
		const auto fetchNames = [=](bool force) {
			state->setTabBusy(UserTab::Names, true);
			scheduleTabRefresh(UserTab::Names);
			Client::Instance().fetchUserNames(
				state->userId,
				[=](ApiResult<std::vector<HistoryEntry>> res) {
					state->setTabBusy(UserTab::Names, false);
					if (res.ok) {
						state->names.assign(std::move(res));
						state->setTabError(UserTab::Names, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Names,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Names);
				},
				force);
		};
		if (!state->names.data) {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadNames(tr::now),
				3.0,
				[=] { fetchNames(false); });
			break;
		}
		AddFreshnessStrip(
			body,
			state->names.fetchedAtMs,
			state->names.fromCache,
			FmtCount(int64_t(state->names.data->size())),
			tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"3"_q),
			[=] { fetchNames(true); });
		if (state->names.data->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			break;
		}
		Ui::InputField *filterField = nullptr;
		if (state->names.data->size() > 6) {
			filterField = body->add(
				object_ptr<Ui::InputField>(
					body,
					st::defaultInputField,
					tr::luxury_FunStatFilterPlaceholder(),
					state->namesFilter),
				st::luxuryFunStatInputPadding);
		}
		const auto listHost = body->add(object_ptr<Ui::VerticalLayout>(body));
		const auto listCurrent = std::make_shared<QPointer<Ui::VerticalLayout>>();
		const auto renderNamesList = [=] {
			if (!listHost) {
				return;
			}
			if (*listCurrent) {
				delete *listCurrent;
			}
			auto *list = listHost->add(object_ptr<Ui::VerticalLayout>(listHost));
			*listCurrent = list;
			const auto q = state->namesFilter.trimmed().toLower();
			auto shown = 0;
			for (const auto &entry : *state->names.data) {
				const auto name = QStr(entry.value);
				if (!q.isEmpty() && !name.toLower().contains(q)) {
					continue;
				}
				AddCopyCard(box, list, name, FmtDate(entry.dateTime), name);
				++shown;
			}
			if (shown == 0) {
				list->add(
					object_ptr<Ui::FlatLabel>(list, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
			}
		};
		renderNamesList();
		if (filterField) {
			filterField->changes() | rpl::on_next([=] {
				state->namesFilter = filterField->getLastText();
				renderNamesList();
			}, filterField->lifetime());
		}
	} break;

	case UserTab::Usernames: {
		const auto fetchUsernames = [=](bool force) {
			state->setTabBusy(UserTab::Usernames, true);
			scheduleTabRefresh(UserTab::Usernames);
			Client::Instance().fetchUserUsernames(
				state->userId,
				[=](ApiResult<std::vector<HistoryEntry>> res) {
					state->setTabBusy(UserTab::Usernames, false);
					if (res.ok) {
						state->usernames.assign(std::move(res));
						state->setTabError(UserTab::Usernames, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Usernames,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Usernames);
				},
				force);
		};
		if (!state->usernames.data) {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadUsernames(tr::now),
				3.0,
				[=] { fetchUsernames(false); });
			break;
		}
		AddFreshnessStrip(
			body,
			state->usernames.fetchedAtMs,
			state->usernames.fromCache,
			FmtCount(int64_t(state->usernames.data->size())),
			tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"3"_q),
			[=] { fetchUsernames(true); });
		if (state->usernames.data->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			break;
		}
		for (const auto &entry : *state->usernames.data) {
			const auto uname = QStr(entry.value);
			const auto display = uname.startsWith(QChar('@')) ? uname : (QChar('@') + uname);
			const auto row = body->add(
				object_ptr<HorizontalSplit>(body),
				st::luxuryFunStatRowMargin,
				style::al_justify);
			const auto card = row->add(
				object_ptr<CardButton>(row, display, FmtDate(entry.dateTime)),
				1);
			card->setClickedCallback([boxWeak, display] {
				QGuiApplication::clipboard()->setText(display);
				if (boxWeak) {
					boxWeak->showToast(tr::lng_text_copied(tr::now));
				}
			});
			const auto cachedUsage = Client::Instance().peekUsernameUsage(display);
			const auto usageBtn = row->add(
				object_ptr<FunStatButton>(
					row,
					cachedUsage ? u"✓ 0.1 кр."_q : u"0.1 кр."_q,
					ButtonTone::Neutral,
					ButtonSize::Compact));
			usageBtn->setToolTip(tr::luxury_FunStatCheckUsernameUsage(
				tr::now,
				lt_username,
				display));
			usageBtn->setClickedCallback([=] {
				const auto seq = ++state->usageSeq;
				state->loadingUsage = true;
				state->lastCheckedUsername = display;
				scheduleTabRefresh(UserTab::Usernames);
				Client::Instance().fetchUsernameUsage(
					display,
					[=](ApiResult<UsernameUsageInfo> res) {
						if (seq != state->usageSeq) {
							return;
						}
						state->loadingUsage = false;
						if (res.ok) {
							state->lastUsernameUsage.assign(std::move(res));
							state->setTabError(UserTab::Usernames, QString(), 0);
						} else {
							state->setTabError(
								UserTab::Usernames,
								FmtError(res.meta, res.httpStatus),
								res.httpStatus);
						}
						scheduleTabRefresh(UserTab::Usernames);
					});
			});
		}
		if (state->lastUsernameUsage.data) {
			Ui::AddSkip(body);
			AddFreshnessStrip(
				body,
				state->lastUsernameUsage.fetchedAtMs,
				state->lastUsernameUsage.fromCache,
				state->lastCheckedUsername,
				QString(),
				nullptr);
			const auto &u = *state->lastUsernameUsage.data;
			const auto addUsageSection = [&](const QString &heading, const std::vector<std::string> &list) {
				if (list.empty()) {
					return;
				}
				body->add(
					object_ptr<Ui::FlatLabel>(
						body,
						rpl::single(Ui::Text::Bold(heading)),
						st::luxuryFunStatMetaLabel),
					st::luxuryFunStatRowMargin);
				for (const auto &raw : list) {
					const auto text = QStr(raw);
					AddCopyCard(box, body, text, QString(), text);
				}
			};
			addUsageSection(tr::luxury_FunStatActualUsersLabel(tr::now), u.actualUsers);
			addUsageSection(tr::luxury_FunStatPastUsersLabel(tr::now), u.pastUsers);
			addUsageSection(tr::luxury_FunStatActualChatsLabel(tr::now), u.actualGroupsOrChannels);
			addUsageSection(tr::luxury_FunStatMentionsLabel(tr::now), u.mentions);
		}
	} break;

	case UserTab::Groups: {
		const auto fetchGroups = [=](bool force) {
			state->setTabBusy(UserTab::Groups, true);
			scheduleTabRefresh(UserTab::Groups);
			Client::Instance().fetchUserGroups(
				state->userId,
				[=](ApiResult<std::vector<UserGroupEntry>> res) {
					state->setTabBusy(UserTab::Groups, false);
					if (res.ok) {
						state->groups.assign(std::move(res));
						state->groupsLimit = kListBatchSize;
						state->setTabError(UserTab::Groups, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Groups,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Groups);
				},
				force);
		};
		if (!state->groups.data) {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadGroups(tr::now),
				5.0,
				[=] { fetchGroups(false); });
			break;
		}
		AddFreshnessStrip(
			body,
			state->groups.fetchedAtMs,
			state->groups.fromCache,
			FmtCount(int64_t(state->groups.data->size())),
			tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"5"_q),
			[=] { fetchGroups(true); });
		if (state->groups.data->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			break;
		}
		Ui::InputField *filterField = nullptr;
		if (state->groups.data->size() > 5) {
			filterField = body->add(
				object_ptr<Ui::InputField>(
					body,
					st::defaultInputField,
					tr::luxury_FunStatFilterPlaceholder(),
					state->groupsFilter),
				st::luxuryFunStatInputPadding);
		}
		const auto listHost = body->add(object_ptr<Ui::VerticalLayout>(body));
		const auto listCurrent = std::make_shared<QPointer<Ui::VerticalLayout>>();
		auto renderGroupsList = std::make_shared<Fn<void()>>();
		*renderGroupsList = [=] {
			if (!listHost) {
				return;
			}
			if (*listCurrent) {
				delete *listCurrent;
			}
			auto *list = listHost->add(object_ptr<Ui::VerticalLayout>(listHost));
			*listCurrent = list;
			const auto q = state->groupsFilter.trimmed().toLower();
			auto totalMatched = 0;
			auto shown = 0;
			for (const auto &g : *state->groups.data) {
				const auto title = !g.chat.title.empty()
					? QStr(g.chat.title)
					: QString::number(g.chat.id);
				const auto uname = QStr(g.chat.username);
				if (!q.isEmpty()
					&& !title.toLower().contains(q)
					&& !uname.toLower().contains(q)
					&& !QString::number(g.chat.id).contains(q)) {
					continue;
				}
				++totalMatched;
				if (shown >= state->groupsLimit) {
					continue;
				}
				auto parts = QStringList();
				if (!uname.isEmpty()) {
					parts.push_back(u"@"_q + uname);
				}
				parts.push_back(u"%1 %2"_q.arg(FmtCount(g.messagesCount), tr::luxury_FunStatMessagesLabel(tr::now).toLower()));
				parts.push_back(u"%1 – %2"_q.arg(FmtDate(g.firstMessage), FmtDate(g.lastMessage)));
				if (g.isAdmin) {
					parts.push_back(u"Admin"_q);
				}
				if (g.isLeft) {
					parts.push_back(u"Left"_q);
				}

				const auto row = list->add(
					object_ptr<HorizontalSplit>(list),
					st::luxuryFunStatRowMargin,
					style::al_justify);
				const auto card = row->add(
					object_ptr<CardButton>(row, title, parts.join(u" • "_q)),
					1);
				const auto gidStr = QString::number(g.chat.id);
				card->setClickedCallback([boxWeak, gidStr] {
					QGuiApplication::clipboard()->setText(gidStr);
					if (boxWeak) {
						boxWeak->showToast(tr::lng_text_copied(tr::now));
					}
				});
				const auto msgsBtn = row->add(
					object_ptr<FunStatButton>(
						row,
						tr::luxury_FunStatMessagesInChat(tr::now),
						ButtonTone::Neutral,
						ButtonSize::Compact));
				const auto chatId = g.chat.id;
				msgsBtn->setClickedCallback([=] {
					state->msgGroupId = chatId;
					state->msgGroupTitle = title;
					state->msgPage = 1;
					state->messages = CachedSlice<PagedMessages>{};
					if (auto cached = Client::Instance().peekUserMessages(
							state->userId,
							state->msgGroupId,
							state->msgQuery,
							state->msgPage,
							kDefaultPageSize)) {
						state->messages.assign(std::move(*cached));
					}
					state->tab = UserTab::Messages;
					if (boxWeak) {
						boxWeak->scrollToY(0);
					}
					ScheduleRefreshUserTabBody(boxWeak, controllerWeak, state);
				});
				++shown;
			}
			if (totalMatched == 0) {
				list->add(
					object_ptr<Ui::FlatLabel>(list, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
			} else if (totalMatched > shown) {
				const auto moreBtn = list->add(
					object_ptr<FunStatButton>(
						list,
						tr::luxury_FunStatShowMore(
							tr::now,
							lt_items,
							FmtCount(totalMatched - shown)),
						ButtonTone::Neutral,
						ButtonSize::Compact),
					st::luxuryFunStatControlsPadding,
					style::al_justify);
				moreBtn->setClickedCallback([=] {
					state->groupsLimit += kListBatchSize;
					if (boxWeak) {
						Ui::PostponeCall(boxWeak, *renderGroupsList);
					}
				});
			}
		};
		(*renderGroupsList)();
		if (filterField) {
			filterField->changes() | rpl::on_next([=] {
				state->groupsFilter = filterField->getLastText();
				state->groupsLimit = kListBatchSize;
				(*renderGroupsList)();
			}, filterField->lifetime());
		}
	} break;

	case UserTab::Messages: {
		if (state->msgGroupId) {
			const auto chipRow = body->add(
				object_ptr<HorizontalSplit>(body),
				st::luxuryFunStatControlsPadding,
				style::al_justify);
			const auto chip = chipRow->add(
				object_ptr<FunStatButton>(
					chipRow,
					tr::luxury_FunStatGroupFilterChip(
						tr::now,
						lt_title,
						state->msgGroupTitle.isEmpty()
							? QString::number(*state->msgGroupId)
							: state->msgGroupTitle),
					ButtonTone::Accent,
					ButtonSize::Compact));
			chip->setClickedCallback([=] {
				state->msgGroupId = std::nullopt;
				state->msgGroupTitle.clear();
				state->msgPage = 1;
				state->messages = CachedSlice<PagedMessages>{};
				scheduleTabRefresh(UserTab::Messages);
			});
		}

		const auto searchRow = body->add(
			object_ptr<HorizontalSplit>(body),
			st::luxuryFunStatInputPadding,
			style::al_justify);
		const auto filterField = searchRow->add(
			object_ptr<Ui::InputField>(
				searchRow,
				st::defaultInputField,
				tr::luxury_FunStatMessagesFilterPlaceholder(),
				state->msgQuery),
			1);
		const auto fieldWeak = QPointer<Ui::InputField>(filterField);
		const auto runSearch = [=](int page, bool force) {
			if (fieldWeak) {
				state->msgQuery = fieldWeak->getLastText();
			}
			state->msgPage = std::max(page, 1);
			const auto seq = ++state->messagesSeq;
			state->setTabBusy(UserTab::Messages, true);
			if (boxWeak) {
				boxWeak->scrollToY(0);
			}
			scheduleTabRefresh(UserTab::Messages);
			Client::Instance().fetchUserMessages(
				state->userId,
				state->msgGroupId,
				state->msgQuery,
				state->msgPage,
				kDefaultPageSize,
				[=](ApiResult<PagedMessages> res) {
					if (seq != state->messagesSeq) {
						return;
					}
					state->setTabBusy(UserTab::Messages, false);
					if (res.ok) {
						state->messages.assign(std::move(res));
						state->setTabError(UserTab::Messages, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Messages,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Messages);
				},
				force);
		};
		filterField->submits() | rpl::on_next([=] {
			runSearch(1, false);
		}, filterField->lifetime());

		const auto loadBtn = searchRow->add(
			object_ptr<FunStatButton>(
				searchRow,
				tr::luxury_FunStatLoadMessages(tr::now),
				ButtonTone::Accent,
				ButtonSize::Action));
		loadBtn->setClickedCallback([=] { runSearch(1, false); });

		if (state->messages.data) {
			const auto &p = state->messages.data->paging;
			AddFreshnessStrip(
				body,
				state->messages.fetchedAtMs,
				state->messages.fromCache,
				FmtCount(p.total),
				tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"≤10"_q),
				[=] { runSearch(state->msgPage, true); });

			if (state->messages.data->items.empty()) {
				body->add(
					object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
			} else {
				for (const auto &m : state->messages.data->items) {
					const auto head = u"%1 • %2"_q.arg(
						m.group.title.empty() ? QString::number(m.group.id) : QStr(m.group.title),
						FmtDate(m.date));
					const auto text = !m.text.empty()
						? QStr(m.text)
						: (u"[%1]"_q.arg(QStr(m.mediaName)));
					AddCopyCard(box, body, text, head, text);
				}
				AddPaginationRow(
					body,
					p.currentPage,
					p.totalPages,
					p.total,
					p.currentPage > 1,
					p.currentPage < p.totalPages,
					[=](int targetPage) { runSearch(targetPage, false); });
			}
		}
	} break;

	case UserTab::Gifts: {
		const auto runGifts = [=](int page, bool force) {
			state->giftsPage = std::max(page, 1);
			const auto seq = ++state->giftsSeq;
			state->setTabBusy(UserTab::Gifts, true);
			if (boxWeak) {
				boxWeak->scrollToY(0);
			}
			scheduleTabRefresh(UserTab::Gifts);
			Client::Instance().fetchUserGiftsRelation(
				state->userId,
				state->giftsPage,
				kDefaultPageSize,
				[=](ApiResult<std::vector<GiftRelationEntry>> res) {
					if (seq != state->giftsSeq) {
						return;
					}
					state->setTabBusy(UserTab::Gifts, false);
					if (res.ok) {
						state->gifts.assign(std::move(res));
						state->setTabError(UserTab::Gifts, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Gifts,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Gifts);
				},
				force);
		};
		if (!state->gifts.data) {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadGifts(tr::now),
				5.0,
				[=] { runGifts(state->giftsPage, false); });
			break;
		}
		AddFreshnessStrip(
			body,
			state->gifts.fetchedAtMs,
			state->gifts.fromCache,
			FmtCount(int64_t(state->gifts.data->size())),
			tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"5"_q),
			[=] { runGifts(state->giftsPage, true); });
		if (state->gifts.data->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
		} else {
			for (const auto &g : *state->gifts.data) {
				const auto fromName = u"%1 %2"_q.arg(QStr(g.fromFirstName), QStr(g.fromLastName)).trimmed();
				const auto toName = u"%1 %2"_q.arg(QStr(g.toFirstName), QStr(g.toLastName)).trimmed();
				const auto primary = u"%1 → %2"_q.arg(
					fromName.isEmpty() ? QString::number(g.fromUserId) : fromName,
					toName.isEmpty() ? QString::number(g.toUserId) : toName);
				const auto sub = u"%1 • %2 → %3"_q
					.arg(FmtDate(g.lastGiftDate))
					.arg(g.fromUsername.empty() ? QString::number(g.fromUserId) : (u"@"_q + QStr(g.fromUsername)))
					.arg(g.toUsername.empty() ? QString::number(g.toUserId) : (u"@"_q + QStr(g.toUsername)));
				AddCopyCard(box, body, primary, sub, primary);
			}
			AddPaginationRow(
				body,
				state->giftsPage,
				state->giftsPage + (int(state->gifts.data->size()) >= kDefaultPageSize ? 1 : 0),
				int64_t(state->gifts.data->size()),
				state->giftsPage > 1,
				int(state->gifts.data->size()) >= kDefaultPageSize,
				[=](int targetPage) { runGifts(targetPage, false); });
		}
	} break;

	case UserTab::Stickers: {
		const auto fetchStickers = [=](bool force) {
			state->setTabBusy(UserTab::Stickers, true);
			scheduleTabRefresh(UserTab::Stickers);
			Client::Instance().fetchUserStickers(
				state->userId,
				[=](ApiResult<std::vector<StickerPackEntry>> res) {
					state->setTabBusy(UserTab::Stickers, false);
					if (res.ok) {
						state->stickers.assign(std::move(res));
						state->setTabError(UserTab::Stickers, QString(), 0);
					} else {
						state->setTabError(
							UserTab::Stickers,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::Stickers);
				},
				force);
		};
		if (!state->stickers.data) {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadStickers(tr::now),
				1.0,
				[=] { fetchStickers(false); });
			break;
		}
		AddFreshnessStrip(
			body,
			state->stickers.fetchedAtMs,
			state->stickers.fromCache,
			FmtCount(int64_t(state->stickers.data->size())),
			tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"1"_q),
			[=] { fetchStickers(true); });
		if (state->stickers.data->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			break;
		}
		Ui::InputField *filterField = nullptr;
		if (state->stickers.data->size() > 5) {
			filterField = body->add(
				object_ptr<Ui::InputField>(
					body,
					st::defaultInputField,
					tr::luxury_FunStatFilterPlaceholder(),
					state->stickersFilter),
				st::luxuryFunStatInputPadding);
		}
		const auto listHost = body->add(object_ptr<Ui::VerticalLayout>(body));
		const auto listCurrent = std::make_shared<QPointer<Ui::VerticalLayout>>();
		const auto renderStickersList = [=] {
			if (!listHost) {
				return;
			}
			if (*listCurrent) {
				delete *listCurrent;
			}
			auto *list = listHost->add(object_ptr<Ui::VerticalLayout>(listHost));
			*listCurrent = list;
			const auto q = state->stickersFilter.trimmed().toLower();
			auto shown = 0;
			for (const auto &s : *state->stickers.data) {
				const auto title = !s.title.empty() ? QStr(s.title) : QStr(s.shortName);
				const auto link = !s.shortName.empty()
					? (u"https://t.me/addstickers/"_q + QStr(s.shortName))
					: QString::number(s.stickerSetId);
				if (!q.isEmpty() && !title.toLower().contains(q) && !link.toLower().contains(q)) {
					continue;
				}
				const auto sub = u"%1 • %2 – %3 • %4"_q
					.arg(FmtCount(s.stickersCount))
					.arg(FmtDate(s.minSeen), FmtDate(s.lastSeen), link);
				AddCopyCard(box, list, title, sub, link);
				++shown;
			}
			if (shown == 0) {
				list->add(
					object_ptr<Ui::FlatLabel>(list, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
			}
		};
		renderStickersList();
		if (filterField) {
			filterField->changes() | rpl::on_next([=] {
				state->stickersFilter = filterField->getLastText();
				renderStickersList();
			}, filterField->lifetime());
		}
	} break;

	case UserTab::CommonGroups: {
		const auto fetchCommon = [=](bool force) {
			state->setTabBusy(UserTab::CommonGroups, true);
			scheduleTabRefresh(UserTab::CommonGroups);
			Client::Instance().fetchUserCommonGroupsStat(
				state->userId,
				[=](ApiResult<std::vector<CommonGroupStatEntry>> res) {
					state->setTabBusy(UserTab::CommonGroups, false);
					if (res.ok) {
						state->commonGroups.assign(std::move(res));
						state->setTabError(UserTab::CommonGroups, QString(), 0);
					} else {
						state->setTabError(
							UserTab::CommonGroups,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					scheduleTabRefresh(UserTab::CommonGroups);
				},
				force);
		};
		if (!state->commonGroups.data) {
			AddPaidPrompt(
				body,
				tr::luxury_FunStatLoadCommonGroups(tr::now),
				5.0,
				[=] { fetchCommon(false); });
			break;
		}
		AddFreshnessStrip(
			body,
			state->commonGroups.fetchedAtMs,
			state->commonGroups.fromCache,
			FmtCount(int64_t(state->commonGroups.data->size())),
			tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"5"_q),
			[=] { fetchCommon(true); });
		if (state->commonGroups.data->empty()) {
			body->add(
				object_ptr<Ui::FlatLabel>(body, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
				st::luxuryFunStatControlsPadding);
			break;
		}
		Ui::InputField *filterField = nullptr;
		if (state->commonGroups.data->size() > 5) {
			filterField = body->add(
				object_ptr<Ui::InputField>(
					body,
					st::defaultInputField,
					tr::luxury_FunStatFilterPlaceholder(),
					state->commonFilter),
				st::luxuryFunStatInputPadding);
		}
		const auto listHost = body->add(object_ptr<Ui::VerticalLayout>(body));
		const auto listCurrent = std::make_shared<QPointer<Ui::VerticalLayout>>();
		const auto renderCommonList = [=] {
			if (!listHost) {
				return;
			}
			if (*listCurrent) {
				delete *listCurrent;
			}
			auto *list = listHost->add(object_ptr<Ui::VerticalLayout>(listHost));
			*listCurrent = list;
			const auto q = state->commonFilter.trimmed().toLower();
			auto shown = 0;
			for (const auto &c : *state->commonGroups.data) {
				const auto name = u"%1 %2"_q.arg(QStr(c.firstName), QStr(c.lastName)).trimmed();
				const auto title = !name.isEmpty() ? name : QString::number(c.userId);
				const auto uname = QStr(c.username);
				if (!q.isEmpty()
					&& !title.toLower().contains(q)
					&& !uname.toLower().contains(q)
					&& !QString::number(c.userId).contains(q)) {
					continue;
				}
				const auto sub = u"%1 • %2 %3%4"_q
					.arg(uname.isEmpty() ? QString::number(c.userId) : (u"@"_q + uname))
					.arg(FmtCount(c.commonGroups))
					.arg(tr::luxury_FunStatGroupsLabel(tr::now).toLower())
					.arg(c.isUserActive ? QString() : (u" • "_q + tr::luxury_FunStatStatusInactive(tr::now)));
				AddCopyCard(box, list, title, sub, QString::number(c.userId));
				++shown;
			}
			if (shown == 0) {
				list->add(
					object_ptr<Ui::FlatLabel>(list, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
			}
		};
		renderCommonList();
		if (filterField) {
			filterField->changes() | rpl::on_next([=] {
				state->commonFilter = filterField->getLastText();
				renderCommonList();
			}, filterField->lifetime());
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
	const auto userId = FunStatPeerId(user);
	const auto peerName = user->name();
	const auto controllerWeak = base::make_weak(controller);

	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setWidth(st::luxuryFunStatBoxWidth);
		box->setMinHeight(st::luxuryFunStatBoxMinHeight);
		box->setMaxHeight(st::luxuryFunStatBoxMaxHeight);
		box->setTitle(rpl::single(u"FunStat — "_q + peerName));

		auto state = std::make_shared<UserBoxState>();
		state->userId = userId;
		if (initialMin) {
			state->min.data = std::move(initialMin);
		}
		if (initialRep) {
			state->rep.data = std::move(initialRep);
		}
		PopulateUserCacheFromDisk(state);

		const auto pinnedTop = box->setPinnedToTopContent(
			object_ptr<Ui::VerticalLayout>(box));
		const auto uname = user->username();
		AddHeaderBanner(
			box,
			pinnedTop,
			userId,
			uname.isEmpty() ? QString() : (u"@"_q + uname));

		state->tabBarHost = pinnedTop->add(object_ptr<Ui::VerticalLayout>(pinnedTop));
		Ui::AddDivider(pinnedTop);
		state->contentHost = box->verticalLayout()->add(
			object_ptr<Ui::VerticalLayout>(box->verticalLayout()));

		const auto boxWeak = QPointer<Ui::GenericBox>(box);
		RebuildTabBar(boxWeak, controllerWeak, state);
		RefreshUserTabBodyNow(box, controllerWeak, state);

		if (!Client::Instance().balanceSnapshot().amount) {
			Client::Instance().refreshBalance(nullptr);
		}
		if (!state->min.data) {
			Client::Instance().fetchUserStatsMin(
				state->userId,
				[=](ApiResult<UserStatsMin> res) {
					if (!boxWeak) {
						return;
					}
					if (res.ok) {
						state->min.assign(std::move(res));
						state->setTabError(UserTab::Overview, QString(), 0);
					} else if (res.httpStatus != 404 && state->tabErrors[size_t(UserTab::Overview)].isEmpty()) {
						state->setTabError(
							UserTab::Overview,
							FmtError(res.meta, res.httpStatus),
							res.httpStatus);
					}
					ScheduleRefreshUserTabBody(
						boxWeak,
						controllerWeak,
						state,
						UserTab::Overview,
						true);
				});
		}
		if (!state->rep.data) {
			Client::Instance().fetchUserReputation(
				state->userId,
				[=](ApiResult<UserReputation> res) {
					if (!boxWeak) {
						return;
					}
					if (res.ok) {
						state->rep.assign(std::move(res));
						ScheduleRefreshUserTabBody(
							boxWeak,
							controllerWeak,
							state,
							UserTab::Overview,
							true);
					}
				});
		}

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
	const auto groupId = FunStatPeerId(peer);
	const auto title = peer->name();
	const auto peerUsername = peer->username();
	const auto controllerWeak = base::make_weak(controller);

	controller->show(Box([=](not_null<Ui::GenericBox*> box) {
		box->setWidth(st::luxuryFunStatBoxWidth);
		box->setMinHeight(st::luxuryFunStatBoxMinHeight);
		box->setMaxHeight(st::luxuryFunStatBoxMaxHeight);
		box->setTitle(rpl::single(u"FunStat — "_q + title));

		enum class GroupTab {
			Info,
			Members,
		};
		enum class MemberFilter {
			All,
			Admins,
			Premium,
			Today,
		};
		struct GroupBoxState {
			GroupTab tab = GroupTab::Info;
			CachedSlice<GroupInfo> info;
			CachedSlice<std::vector<GroupMemberEntry>> members;
			MemberFilter memberFilter = MemberFilter::All;
			QString memberQuery;
			int membersLimit = kListBatchSize;
			QString infoError;
			int infoErrorStatus = 0;
			QString membersError;
			int membersErrorStatus = 0;
			bool loadingInfo = false;
			bool loadingMembers = false;
			QPointer<Ui::VerticalLayout> tabsHost;
			QPointer<Ui::RpWidget> tabsRow;
			QPointer<Ui::VerticalLayout> current;
		};
		auto state = std::make_shared<GroupBoxState>();
		if (auto cachedInfo = Client::Instance().peekGroupInfo(groupId)) {
			state->info.assign(std::move(*cachedInfo));
		}
		if (auto cachedMembers = Client::Instance().peekGroupMembers(groupId)) {
			state->members.assign(std::move(*cachedMembers));
		}

		const auto pinnedTop = box->setPinnedToTopContent(
			object_ptr<Ui::VerticalLayout>(box));
		AddHeaderBanner(
			box,
			pinnedTop,
			groupId,
			peerUsername.isEmpty() ? QString() : (u"@"_q + peerUsername));

		state->tabsHost = pinnedTop->add(object_ptr<Ui::VerticalLayout>(pinnedTop));
		Ui::AddDivider(pinnedTop);
		const auto resultsHost = box->verticalLayout()->add(
			object_ptr<Ui::VerticalLayout>(box->verticalLayout()));

		const auto boxWeak = QPointer<Ui::GenericBox>(box);
		if (!Client::Instance().balanceSnapshot().amount) {
			Client::Instance().refreshBalance(nullptr);
		}

		auto render = std::make_shared<Fn<void()>>();
		*render = [=] {
			if (!boxWeak || !state->tabsHost) {
				return;
			}
			if (state->tabsRow) {
				delete state->tabsRow;
			}
			if (state->current) {
				delete state->current;
			}
			state->current = resultsHost->add(object_ptr<Ui::VerticalLayout>(resultsHost));

			const auto tabRow = state->tabsHost->add(
				object_ptr<HorizontalSplit>(state->tabsHost),
				st::luxuryFunStatControlsPadding,
				style::al_justify);
			state->tabsRow = tabRow;

			const auto infoShort = tr::luxury_FunStatLoadGroupInfo(tr::now).split(u" ("_q).first();
			const auto infoTabText = state->loadingInfo
				? (u"⏳ "_q + infoShort)
				: (state->info.data
					? (u"✓ "_q + infoShort)
					: tr::luxury_FunStatLoadGroupInfo(tr::now));
			const auto membersShort = tr::luxury_FunStatMembersCountLabel(tr::now);
			const auto membersTabText = state->loadingMembers
				? (u"⏳ "_q + membersShort)
				: (state->members.data
					? u"✓ %1 (%2)"_q
						.arg(membersShort)
						.arg(FmtCount(int64_t(state->members.data->size())))
					: tr::luxury_FunStatLoadGroupMembers(tr::now));

			const auto infoTabBtn = tabRow->add(
				object_ptr<FunStatButton>(
					tabRow,
					infoTabText,
					state->tab == GroupTab::Info ? ButtonTone::Accent : ButtonTone::Neutral,
					ButtonSize::Compact),
				1);
			infoTabBtn->setIsPageTab(true);
			infoTabBtn->setSelected(state->tab == GroupTab::Info);
			infoTabBtn->setClickedCallback([=] {
				if (state->tab == GroupTab::Info) {
					return;
				}
				state->tab = GroupTab::Info;
				if (boxWeak) {
					boxWeak->scrollToY(0);
				}
				Ui::PostponeCall(boxWeak, *render);
			});

			const auto membersTabBtn = tabRow->add(
				object_ptr<FunStatButton>(
					tabRow,
					membersTabText,
					state->tab == GroupTab::Members ? ButtonTone::Accent : ButtonTone::Neutral,
					ButtonSize::Compact),
				1);
			membersTabBtn->setIsPageTab(true);
			membersTabBtn->setSelected(state->tab == GroupTab::Members);
			membersTabBtn->setClickedCallback([=] {
				if (state->tab == GroupTab::Members) {
					return;
				}
				state->tab = GroupTab::Members;
				if (boxWeak) {
					boxWeak->scrollToY(0);
				}
				Ui::PostponeCall(boxWeak, *render);
			});

			auto *out = state->current.data();
			const auto busy = (state->tab == GroupTab::Info)
				? state->loadingInfo
				: state->loadingMembers;
			if (busy) {
				out->add(
					object_ptr<Ui::FlatLabel>(out, tr::luxury_FunStatLoading(), st::luxuryFunStatMetaLabel),
					st::luxuryFunStatControlsPadding);
				return;
			}

			if (state->tab == GroupTab::Info) {
				if (!state->infoError.isEmpty()) {
					AddAuthShortcutIfNeeded(boxWeak, controllerWeak, out, state->infoErrorStatus, state->infoError);
					state->infoError.clear();
					state->infoErrorStatus = 0;
				}
				const auto fetchInfo = [=](bool force) {
					state->loadingInfo = true;
					Ui::PostponeCall(boxWeak, *render);
					Client::Instance().fetchGroupInfo(
						groupId,
						[=](ApiResult<GroupInfo> res) {
							if (!boxWeak) {
								return;
							}
							state->loadingInfo = false;
							if (res.ok) {
								state->info.assign(std::move(res));
								state->infoError.clear();
								state->infoErrorStatus = 0;
							} else {
								state->infoError = FmtError(res.meta, res.httpStatus);
								state->infoErrorStatus = res.httpStatus;
							}
							Ui::PostponeCall(boxWeak, *render);
						},
						force);
				};
				if (!state->info.data) {
					AddPaidPrompt(
						out,
						tr::luxury_FunStatLoadGroupInfo(tr::now),
						0.01,
						[=] { fetchInfo(false); });
					return;
				}
				AddFreshnessStrip(
					out,
					state->info.fetchedAtMs,
					state->info.fromCache,
					QString(),
					tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"0.01"_q),
					[=] { fetchInfo(true); });

				const auto &g = *state->info.data;
				std::vector<MetricItem> grid;
				if (!g.chat.title.empty()) {
					grid.push_back({ tr::luxury_FunStatGroupTitleLabel(tr::now), QStr(g.chat.title) });
				}
				grid.push_back({ tr::luxury_FunStatGroupTypeLabel(tr::now), GroupTypeLabel(g.chat) });
				if (!g.chat.username.empty()) {
					const auto at = u"@"_q + QStr(g.chat.username);
					grid.push_back({ tr::luxury_FunStatUsernameLabel(tr::now), at, at });
				}
				if (g.membersCount) {
					grid.push_back({
						tr::luxury_FunStatMembersCountLabel(tr::now),
						FmtCount(*g.membersCount),
						QString::number(*g.membersCount),
					});
				}
				if (g.messagesCount) {
					grid.push_back({
						tr::luxury_FunStatMessagesLabel(tr::now),
						FmtCount(*g.messagesCount),
						QString::number(*g.messagesCount),
					});
				}
				if (!g.chat.link.empty()) {
					const auto link = QStr(g.chat.link);
					grid.push_back({
						tr::luxury_FunStatLinkLabel(tr::now),
						link,
						link,
						nullptr,
						true,
					});
				}
				grid.push_back({
					tr::luxury_FunStatTodayStatLabel(tr::now),
					g.todayStatSummary.empty()
						? tr::luxury_FunStatNoTodayStat(tr::now)
						: QStr(g.todayStatSummary),
					QString(),
					nullptr,
					true,
				});
				if (!g.description.empty()) {
					grid.push_back({
						tr::luxury_FunStatAboutLabel(tr::now),
						QStr(g.description),
						QString(),
						nullptr,
						true,
					});
				}
				AddMetricGrid(box, out, std::move(grid));
			} else {
				if (!state->membersError.isEmpty()) {
					AddAuthShortcutIfNeeded(boxWeak, controllerWeak, out, state->membersErrorStatus, state->membersError);
					state->membersError.clear();
					state->membersErrorStatus = 0;
				}
				const auto fetchMembers = [=](bool force) {
					state->loadingMembers = true;
					Ui::PostponeCall(boxWeak, *render);
					Client::Instance().fetchGroupMembers(
						groupId,
						[=](ApiResult<std::vector<GroupMemberEntry>> res) {
							if (!boxWeak) {
								return;
							}
							state->loadingMembers = false;
							if (res.ok) {
								state->members.assign(std::move(res));
								state->membersLimit = kListBatchSize;
								state->membersError.clear();
								state->membersErrorStatus = 0;
							} else {
								state->membersError = FmtError(res.meta, res.httpStatus);
								state->membersErrorStatus = res.httpStatus;
							}
							Ui::PostponeCall(boxWeak, *render);
						},
						force);
				};
				if (!state->members.data) {
					AddPaidPrompt(
						out,
						tr::luxury_FunStatLoadGroupMembers(tr::now),
						15.0,
						[=] { fetchMembers(false); });
					return;
				}
				const auto &list = *state->members.data;
				auto adminsCount = 0;
				auto premCount = 0;
				auto todayCount = 0;
				for (const auto &m : list) {
					adminsCount += m.isAdmin ? 1 : 0;
					premCount += m.hasPremium ? 1 : 0;
					todayCount += (m.todayMsg > 0) ? 1 : 0;
				}
				AddFreshnessStrip(
					out,
					state->members.fetchedAtMs,
					state->members.fromCache,
					FmtCount(int64_t(list.size())),
					tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"15"_q),
					[=] { fetchMembers(true); });

				if (list.empty()) {
					out->add(
						object_ptr<Ui::FlatLabel>(out, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
						st::luxuryFunStatControlsPadding);
					return;
				}

				const auto chipRow = out->add(
					object_ptr<HorizontalSplit>(out),
					st::luxuryFunStatControlsPadding,
					style::al_justify);
				const auto searchField = out->add(
					object_ptr<Ui::InputField>(
						out,
						st::defaultInputField,
						tr::luxury_FunStatFilterPlaceholder(),
						state->memberQuery),
					st::luxuryFunStatInputPadding);
				const auto listHost = out->add(object_ptr<Ui::VerticalLayout>(out));
				const auto listCurrent = std::make_shared<QPointer<Ui::VerticalLayout>>();
				auto chipButtons = std::make_shared<std::vector<std::pair<MemberFilter, QPointer<FunStatButton>>>>();

				auto renderMembersList = std::make_shared<Fn<void()>>();
				*renderMembersList = [=] {
					for (const auto &[f, chipBtn] : *chipButtons) {
						if (chipBtn) {
							const auto active = (state->memberFilter == f);
							chipBtn->setTone(active ? ButtonTone::Accent : ButtonTone::Neutral);
							chipBtn->setSelected(active);
						}
					}
					if (!listHost) {
						return;
					}
					if (*listCurrent) {
						delete *listCurrent;
					}
					auto *filteredOut = listHost->add(object_ptr<Ui::VerticalLayout>(listHost));
					*listCurrent = filteredOut;
					const auto q = state->memberQuery.trimmed().toLower();
					auto totalMatched = 0;
					auto shown = 0;
					for (const auto &m : *state->members.data) {
						if (state->memberFilter == MemberFilter::Admins && !m.isAdmin) {
							continue;
						}
						if (state->memberFilter == MemberFilter::Premium && !m.hasPremium) {
							continue;
						}
						if (state->memberFilter == MemberFilter::Today && m.todayMsg <= 0) {
							continue;
						}
						const auto full = u"%1 %2"_q.arg(QStr(m.firstName), QStr(m.lastName)).trimmed();
						const auto titleLine = !full.isEmpty()
							? full
							: (!m.name.empty() ? QStr(m.name) : QString::number(m.id));
						const auto uname = m.username.empty() ? QString() : (u"@"_q + QStr(m.username));
						if (!q.isEmpty()
							&& !titleLine.toLower().contains(q)
							&& !uname.toLower().contains(q)
							&& !QString::number(m.id).contains(q)) {
							continue;
						}
						++totalMatched;
						if (shown >= state->membersLimit) {
							continue;
						}
						auto parts = QStringList();
						if (!uname.isEmpty()) {
							parts.push_back(uname);
						}
						parts.push_back(u"ID %1"_q.arg(m.id));
						if (m.isAdmin) {
							parts.push_back(u"Admin"_q);
						}
						if (m.hasPremium) {
							parts.push_back(u"Premium"_q);
						}
						if (m.todayMsg > 0) {
							parts.push_back(u"%1: %2"_q.arg(tr::luxury_FunStatFilterToday(tr::now)).arg(m.todayMsg));
						}
						if (m.dcId > 0) {
							parts.push_back(u"DC%1"_q.arg(m.dcId));
						}
						AddCopyCard(box, filteredOut, titleLine, parts.join(u" • "_q), QString::number(m.id));
						++shown;
					}
					if (totalMatched == 0) {
						filteredOut->add(
							object_ptr<Ui::FlatLabel>(filteredOut, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
							st::luxuryFunStatControlsPadding);
					} else if (totalMatched > shown) {
						const auto moreBtn = filteredOut->add(
							object_ptr<FunStatButton>(
								filteredOut,
								tr::luxury_FunStatShowMore(
									tr::now,
									lt_items,
									FmtCount(totalMatched - shown)),
								ButtonTone::Neutral,
								ButtonSize::Compact),
							st::luxuryFunStatControlsPadding,
							style::al_justify);
						moreBtn->setClickedCallback([=] {
							state->membersLimit += kListBatchSize;
							if (boxWeak) {
								Ui::PostponeCall(boxWeak, *renderMembersList);
							}
						});
					}
				};

				const auto addChip = [&](MemberFilter f, QString label) {
					const auto selected = (state->memberFilter == f);
					const auto btn = chipRow->add(
						object_ptr<FunStatButton>(
							chipRow,
							std::move(label),
							selected ? ButtonTone::Accent : ButtonTone::Neutral,
							ButtonSize::Compact),
						1);
					btn->setSelected(selected);
					chipButtons->push_back({ f, QPointer<FunStatButton>(btn) });
					btn->setClickedCallback([=] {
						state->memberFilter = f;
						state->membersLimit = kListBatchSize;
						(*renderMembersList)();
					});
				};
				addChip(MemberFilter::All, u"%1 (%2)"_q.arg(tr::luxury_FunStatFilterAll(tr::now)).arg(list.size()));
				addChip(MemberFilter::Admins, u"%1 (%2)"_q.arg(tr::luxury_FunStatFilterAdmins(tr::now)).arg(adminsCount));
				addChip(MemberFilter::Premium, u"%1 (%2)"_q.arg(tr::luxury_FunStatFilterPremium(tr::now)).arg(premCount));
				addChip(MemberFilter::Today, u"%1 (%2)"_q.arg(tr::luxury_FunStatFilterToday(tr::now)).arg(todayCount));

				(*renderMembersList)();
				searchField->changes() | rpl::on_next([=] {
					state->memberQuery = searchField->getLastText();
					state->membersLimit = kListBatchSize;
					(*renderMembersList)();
				}, searchField->lifetime());
			}
		};

		(*render)();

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
		box->setMinHeight(st::luxuryFunStatBoxMinHeight);
		box->setMaxHeight(st::luxuryFunStatBoxMaxHeight);
		box->setTitle(tr::luxury_FunStatGlobalSearch());

		const auto pinnedTop = box->setPinnedToTopContent(
			object_ptr<Ui::VerticalLayout>(box));
		AddHeaderBanner(box, pinnedTop, 0);

		const auto searchRow = pinnedTop->add(
			object_ptr<HorizontalSplit>(pinnedTop),
			st::luxuryFunStatInputPadding,
			style::al_justify);
		const auto field = searchRow->add(
			object_ptr<Ui::InputField>(
				searchRow,
				st::defaultInputField,
				tr::luxury_FunStatGlobalSearchPlaceholder(),
				QString()),
			1);
		const auto searchBtn = searchRow->add(
			object_ptr<FunStatButton>(
				searchRow,
				tr::luxury_FunStatGlobalSearchButton(tr::now),
				ButtonTone::Accent,
				ButtonSize::Action));
		Ui::AddDivider(pinnedTop);

		const auto resultsHost = box->verticalLayout()->add(
			object_ptr<Ui::VerticalLayout>(box->verticalLayout()));
		struct SearchState {
			uint64_t seq = 0;
			QPointer<Ui::VerticalLayout> current;
		};
		auto state = std::make_shared<SearchState>();
		const auto boxWeak = QPointer<Ui::GenericBox>(box);
		const auto fieldWeak = QPointer<Ui::InputField>(field);

		if (!Client::Instance().balanceSnapshot().amount) {
			Client::Instance().refreshBalance(nullptr);
		}

		auto run = std::make_shared<std::function<void(int, bool)>>();
		*run = [=](int page, bool force) {
			if (!boxWeak || !fieldWeak) {
				return;
			}
			const auto query = fieldWeak->getLastText().trimmed();
			if (query.isEmpty()) {
				return;
			}
			const auto seq = ++state->seq;
			boxWeak->scrollToY(0);
			Ui::PostponeCall(boxWeak, [=] {
				if (!boxWeak || seq != state->seq) {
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
						if (!boxWeak || seq != state->seq) {
							return;
						}
						Ui::PostponeCall(boxWeak, [=] {
							if (!boxWeak || seq != state->seq) {
								return;
							}
							if (state->current) {
								delete state->current;
							}
							state->current = resultsHost->add(object_ptr<Ui::VerticalLayout>(resultsHost));
							if (!res.ok) {
								AddAuthShortcutIfNeeded(boxWeak, controllerWeak, state->current, res.httpStatus, FmtError(res.meta, res.httpStatus));
								return;
							}
							const auto &p = res.data.paging;
							AddFreshnessStrip(
								state->current,
								res.meta.fetchedAtMs,
								res.meta.fromCache,
								FmtCount(p.total),
								tr::luxury_FunStatRefreshPaid(tr::now, lt_cost, u"0.1"_q),
								[=] { (*run)(p.currentPage, true); });

							if (res.data.items.empty()) {
								state->current->add(
									object_ptr<Ui::FlatLabel>(state->current, tr::luxury_FunStatEmpty(), st::luxuryFunStatMetaLabel),
									st::luxuryFunStatControlsPadding);
								return;
							}
							for (const auto &item : res.data.items) {
								const auto who = !item.username.empty()
									? (u"@"_q + QStr(item.username))
									: QStr(item.name);
								const auto sub = u"%1 • %2 • %3"_q
									.arg(who, item.group.title.empty() ? QString::number(item.group.id) : QStr(item.group.title), FmtDate(item.date));
								AddCopyCard(box, state->current, QStr(item.text), sub, QStr(item.text));
							}
							AddPaginationRow(
								state->current,
								p.currentPage,
								p.totalPages,
								p.total,
								p.currentPage > 1,
								p.currentPage < p.totalPages,
								[=](int targetPage) { (*run)(targetPage, false); });
						});
					},
					force);
			});
		};

		field->submits() | rpl::on_next([=] { (*run)(1, false); }, field->lifetime());
		searchBtn->setClickedCallback([=] { (*run)(1, false); });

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
