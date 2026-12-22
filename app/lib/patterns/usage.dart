import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import '../ui/icons.dart';
import '../ui/marks.dart';
import '../ui/overlay.dart';
import '../ui/press.dart';
import '../ui/status.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'models.dart';

/// A service in the header: the active account's tightest limit, opening every linked account.
/// Axiom never moves work between accounts by itself (docs/research/subscription-auth.md).
class UsageKey extends StatelessWidget {
  const UsageKey(this.service, {required this.onLink, this.onUse, super.key});
  final ServiceView service;

  /// Null where the account is chosen elsewhere: then they are only read.
  final ValueChanged<String>? onUse;
  final VoidCallback onLink;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final hue = service.mark?.color(c);
    final acc = service.accounts.firstWhere((a) => a.id == service.active);
    final known = acc.windows.where((w) => w.used != null).toList()
      ..sort((a, b) => b.used!.compareTo(a.used!));
    final tight =
        acc.windows.where((w) => w.reached).firstOrNull ??
        known.firstOrNull ??
        acc.windows.firstOrNull;
    return AxPopover(
      width: 312,
      alignEnd: false,
      anchor: (context, open, toggle) => Pressable(
        label: '${service.name} usage, ${acc.name}',
        expanded: open,
        onPressed: toggle,
        builder: (context, s) => DecoratedBox(
          decoration: BoxDecoration(
            color: open || s.hovered ? c.tinted(hue) : null,
            borderRadius: BorderRadius.circular(AxRadius.key),
          ),
          child: ConstrainedBox(
            constraints: BoxConstraints(minHeight: t.density.control, maxWidth: 220),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: AxSpace.row),
              child: LayoutBuilder(
                builder: (context, box) {
                  // Reached, and no share said: there is no level to draw.
                  final room =
                      box.maxWidth >= 68 && !(tight != null && tight.reached && tight.used == null);
                  return Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (service.mark case final m?) ...[
                        AxServiceMark(m, size: 15),
                        const SizedBox(width: 8),
                      ],
                      if (room)
                        AxRing(
                          label: '${service.name}, ${acc.name}',
                          value: tight?.used,
                          provenance: tight?.provenance ?? Provenance.unknown,
                          color: hue,
                        ),
                      if (room) const SizedBox(width: 7),
                      Flexible(
                        child: Text(
                          tight == null || (tight.used == null && !tight.reached)
                              ? '–'
                              : tight.text,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: t.type.label.ink(
                            tight != null && tight.reached
                                ? c.attentionText
                                : open || s.hovered
                                ? c.ink1
                                : c.ink2,
                          ),
                        ),
                      ),
                    ],
                  );
                },
              ),
            ),
          ),
        ),
      ),
      panel: (context, close) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, a) in service.accounts.indexed) ...[
            if (i > 0) const SizedBox(height: 6),
            _Account(
              a,
              hue: hue,
              active: a.id == service.active,
              onUse: switch (onUse) {
                null => null,
                final use => () {
                  close();
                  use(a.id);
                },
              },
            ),
          ],
          Padding(
            padding: const EdgeInsets.fromLTRB(AxSpace.row, 8, AxSpace.row, 4),
            child: const Hairline(),
          ),
          Pressable(
            label: 'Link another ${service.name} account',
            onPressed: () {
              close();
              onLink();
            },
            builder: (_, s) => DecoratedBox(
              decoration: BoxDecoration(
                color: s.hovered || s.focused ? c.tinted(hue) : null,
                borderRadius: BorderRadius.circular(AxRadius.key),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: AxSpace.row, vertical: 6),
                child: Row(
                  children: [
                    SizedBox(
                      width: 20,
                      child: Align(
                        alignment: Alignment.centerLeft,
                        child: AxGlyph(AxIcon.plus, color: hue ?? c.ink3),
                      ),
                    ),
                    Expanded(
                      child: Text(
                        'Link another ${service.name} account',
                        style: t.type.ui.ink(c.ink2),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Account extends StatelessWidget {
  const _Account(this.a, {required this.active, required this.onUse, this.hue});
  final Color? hue;
  final AccountView a;
  final bool active;
  final VoidCallback? onUse;
  @override
  Widget build(BuildContext context) {
    // Only read. The one in use has the keyboard, so that the panel begins with it and not at its end.
    if (onUse == null) return Focus(autofocus: active, child: _face(context, null));
    return Pressable(
      label: '${a.name}, ${a.lane}, ${a.identity}',
      selected: active,
      hint: active ? 'In use' : 'Use for new agents',
      onPressed: onUse,
      builder: _face,
    );
  }

  Widget _face(BuildContext context, PressState? s) {
    final t = Ax.of(context), c = t.colors;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: s != null && (s.hovered || s.focused)
            ? c.tinted(hue)
            : active && hue != null
            ? hue!.withValues(alpha: .07)
            : null,
        borderRadius: BorderRadius.circular(AxRadius.key),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(AxSpace.row, 8, AxSpace.row, 10),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            SizedBox(
              width: 20,
              height: 18,
              child: active
                  ? Align(
                      alignment: Alignment.centerLeft,
                      child: AxGlyph(AxIcon.check, color: hue ?? c.liveText),
                    )
                  : null,
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    a.name,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.uiStrong,
                  ),
                  Text(
                    [a.lane, if (a.identity.isNotEmpty) a.identity].join('   '),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: t.type.small.ink(c.ink3),
                  ),
                  if (a.problem case final p?) ...[
                    const SizedBox(height: 4),
                    Text(p, style: t.type.small.ink(c.attentionText)),
                  ],
                  PlanWindows(a.windows, hue: hue),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// The windows of one account: how much of each is used, when it resets, and where the figure is from.
class PlanWindows extends StatelessWidget {
  const PlanWindows(this.windows, {super.key, this.hue});
  final List<UsageWindow> windows;

  /// The service's.
  final Color? hue;

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final w in windows) ...[
          const SizedBox(height: 7),
          // What there is no room for beside its name stands under it.
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            spacing: 8,
            children: [
              Text(w.name, style: t.type.small.ink(c.ink2)),
              Text(
                [w.text, if (w.resets != null) 'resets ${w.resets}'].join(', '),
                style: t.type.small.ink(w.reached ? c.attentionText : c.ink3),
              ),
            ],
          ),
          const SizedBox(height: 3),
          if (w.ahead case final to? when w.used != null)
            Stack(
              children: [
                AxMeter(
                  label: w.name,
                  value: w.used,
                  provenance: w.provenance,
                  thickness: 3,
                  color: hue,
                ),
                Positioned.fill(
                  child: ExcludeSemantics(
                    child: CustomPaint(
                      painter: _Ahead(w.used!, to, (hue ?? c.meterFill).withValues(alpha: .6)),
                    ),
                  ),
                ),
              ],
            )
          else
            AxMeter(
              label: w.name,
              value: w.used,
              provenance: w.provenance,
              thickness: 3,
              color: hue,
            ),
          if (w.provenance != Provenance.reported && w.note == null) ...[
            const SizedBox(height: 2),
            Text(
              '${w.provenance.words[0].toUpperCase()}${w.provenance.words.substring(1)}',
              style: t.type.caption.ink(c.ink3),
            ),
          ],
          if (w.note case final n?) ...[
            const SizedBox(height: 3),
            Text(n, style: t.type.small.ink(c.ink3)),
          ],
        ],
      ],
    );
  }
}

/// Where a level will be, if it goes on so: dashes, because it is an estimate.
class _Ahead extends CustomPainter {
  const _Ahead(this.from, this.to, this.color);
  final double from, to;
  final Color color;
  @override
  void paint(Canvas c, Size s) {
    final end = s.width * to.clamp(0, 1), p = Paint()..color = color;
    final r = Radius.circular(s.height / 2);
    for (var x = s.width * from + 3; x < end - 1; x += 6) {
      c.drawRRect(RRect.fromLTRBR(x, 0, math.min(x + 3, end), s.height, r), p);
    }
  }

  @override
  bool shouldRepaint(_Ahead o) => o.from != from || o.to != to || o.color != color;
}
