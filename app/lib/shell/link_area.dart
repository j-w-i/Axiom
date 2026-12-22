import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../transcript/links.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/overlay.dart';
import '../ui/press.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// Takes the links of a conversation. A file opens in the panel. An address of the web is shown
/// whole, and opens in the person's browser when they say so (T23); nothing opens by itself.
class LinkArea extends StatefulWidget {
  const LinkArea(
    this.store,
    this.session, {
    required this.root,
    required this.child,
    super.key,
    this.names = const {},
    this.onPath,
    this.onBrowser,
  });
  final HostStore store;
  final String session;

  /// The session's folder.
  final String? root;

  /// Of the session's agents.
  final Map<String, String> names;
  final void Function(String path, int? line)? onPath;

  /// An agent's browser is to be shown: it has the page.
  final ValueChanged<String>? onBrowser;
  final Widget child;
  @override
  State<LinkArea> createState() => _LinkAreaState();

  /// Hosts nobody is asked about again, as long as the window is open.
  static final trusted = <String>{};
}

class _LinkAreaState extends State<LinkArea> {
  final _panel = GlobalKey<AxPopoverState>();
  WebLink? _link;
  bool _asks = false;
  Rect _at = Rect.zero;

  /// What went wrong with one that was not asked about.
  String? _problem;

  void _pressed(Link l, Rect at, {bool asks = false}) {
    switch (l) {
      case FileLink(:final path, :final line):
        widget.onPath?.call(path, line);
      case WebLink() when !asks && LinkArea.trusted.contains(l.host) && l.warnings.isEmpty:
        unawaited(
          widget.store.openLink(widget.session, l.address).catchError((Object e) {
            if (mounted) _show(l, at, problem: wordsOf(e));
          }),
        );
      case WebLink():
        _show(l, at, asks: asks);
    }
  }

  void _show(WebLink l, Rect at, {bool asks = false, String? problem}) {
    final box = context.findRenderObject()! as RenderBox;
    _panel.currentState?.close();
    setState(() {
      _link = l;
      _asks = asks;
      _problem = problem;
      _at = box.globalToLocal(at.topLeft) & at.size;
    });
    // Once it stands where the link is.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _panel.currentState?.open();
    });
  }

  @override
  Widget build(BuildContext context) => LinkScope(
    root: widget.onPath == null ? null : widget.root,
    onLink: _pressed,
    child: Stack(
      fit: StackFit.passthrough,
      children: [
        widget.child,
        Positioned.fromRect(
          rect: _at,
          child: IgnorePointer(
            child: AxPopover(
              key: _panel,
              width: 400,
              anchor: (_, _, _) => const SizedBox.expand(),
              panel: (context, close) => switch (_link) {
                null => const SizedBox.shrink(),
                final l when _asks => _Acts(l, close, () => _show(l, _global)),
                final l => Settle(
                  fresh: true,
                  stamp: l.address,
                  child: _Ask(l, widget, close, _problem),
                ),
              },
            ),
          ),
        ),
      ],
    ),
  );

  Rect get _global {
    final box = context.findRenderObject()! as RenderBox;
    return box.localToGlobal(_at.topLeft) & _at.size;
  }
}

enum _Act { open, address, words }

/// What else can be done with one.
class _Acts extends StatelessWidget {
  const _Acts(this.link, this.close, this.onOpen);
  final WebLink link;
  final VoidCallback close, onOpen;
  @override
  Widget build(BuildContext context) => AxMenu<_Act>(
    label: 'Link',
    items: const [
      AxMenuItem(_Act.open, 'Open…', icon: AxIcon.web),
      AxMenuItem(_Act.address, 'Copy address'),
      AxMenuItem(_Act.words, 'Copy words'),
    ],
    onChosen: (a) {
      close();
      switch (a) {
        case _Act.open:
          onOpen();
        case _Act.address:
          unawaited(Clipboard.setData(ClipboardData(text: link.address)));
        case _Act.words:
          unawaited(Clipboard.setData(ClipboardData(text: link.words)));
      }
    },
  );
}

/// All of an address, what is odd about it, and the key that opens it.
class _Ask extends StatefulWidget {
  const _Ask(this.link, this.area, this.close, this.problem);
  final WebLink link;
  final LinkArea area;
  final VoidCallback close;
  final String? problem;
  @override
  State<_Ask> createState() => _AskState();
}

class _AskState extends State<_Ask> {
  late String? _problem = widget.problem;
  bool _again = false, _busy = false, _copied = false;

  /// The agent whose program listens there: its own browser can show it (decision 0021).
  String? _serves;

  @override
  void initState() {
    super.initState();
    if (widget.link.here && widget.area.onBrowser != null) unawaited(_look());
    // The key that takes the keyboard is scrolled to where there is little room; what is to be read
    // first is where it leads.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) Scrollable.maybeOf(context)?.position.jumpTo(0);
    });
  }

  Future<void> _look() async {
    try {
      final jobs = await widget.area.store.jobs();
      final port = widget.link.port;
      final at = jobs
          .where((j) => j.session == widget.area.session && j.ended == null)
          .where((j) => j.processes.any((p) => p.ports.contains(port)))
          .firstOrNull;
      if (mounted) setState(() => _serves = at?.agent);
    } on Object {
      // It is not known: the person's browser is offered all the same.
    }
  }

  Future<void> _do(Future<void> Function() f) async {
    setState(() {
      _busy = true;
      _problem = null;
    });
    try {
      await f();
      if (mounted) widget.close();
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _open() => _do(() async {
    await widget.area.store.openLink(widget.area.session, widget.link.address);
    if (_again) LinkArea.trusted.add(widget.link.host);
  });

  Future<void> _browse(String agent) => _do(() async {
    await widget.area.store.openBrowser(widget.area.session, agent, widget.link.port!);
    widget.area.onBrowser?.call(agent);
  });

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, l = widget.link;
    final (before, host, after) = l.parts;
    final code = t.type.code.copyWith(height: 1.5);
    final name = switch (_serves) {
      null => null,
      final a => oneLine(literal(widget.area.names[a] ?? 'the agent'), 40),
    };
    return Padding(
      padding: const EdgeInsets.all(AxSpace.chip),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text('This link leads to', style: t.type.small.ink(c.ink3)),
          const SizedBox(height: 4),
          // All of it is there, and its host in sight however long the rest is.
          ConstrainedBox(
            constraints: BoxConstraints(
              maxHeight: MediaQuery.textScalerOf(context).scale(code.fontSize! * 1.5) * 6,
            ),
            child: SingleChildScrollView(
              child: Text.rich(
                TextSpan(
                  style: code.ink(c.ink3),
                  children: [
                    TextSpan(text: before),
                    TextSpan(
                      text: host,
                      style: TextStyle(
                        color: c.ink1,
                        fontVariations: const [FontVariation('wght', 640)],
                      ),
                    ),
                    TextSpan(text: after),
                  ],
                ),
              ),
            ),
          ),
          for (final w in l.warnings)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Padding(
                    padding: const EdgeInsets.only(top: 1),
                    child: AxGlyph(AxIcon.warn, color: c.attention),
                  ),
                  const SizedBox(width: 8),
                  Expanded(child: Text(w, style: t.type.label.ink(c.ink1))),
                ],
              ),
            ),
          if (_problem case final p?)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Semantics(
                liveRegion: true,
                child: Text(visible(p), style: t.type.label.ink(c.faultText)),
              ),
            ),
          const SizedBox(height: 12),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              if (_serves case final a?)
                AxButton(
                  label: 'Open in $name\'s browser',
                  tone: AxTone.primary,
                  onPressed: _busy ? null : () => unawaited(_browse(a)),
                ),
              AxButton(
                label: 'Open in browser',
                tone: _serves == null ? AxTone.primary : AxTone.key,
                autofocus: true,
                onPressed: _busy ? null : () => unawaited(_open()),
              ),
              AxButton(
                label: _copied ? 'Copied' : 'Copy',
                onPressed: () {
                  unawaited(Clipboard.setData(ClipboardData(text: l.address)));
                  setState(() => _copied = true);
                },
              ),
            ],
          ),
          // One that has to be looked at is looked at each time.
          if (l.warnings.isEmpty) ...[
            const SizedBox(height: 10),
            AxCheck(
              label: 'Do not ask for ${oneLine(literal(l.host), 60)} again in this window',
              value: _again,
              onChanged: (v) => setState(() => _again = v),
            ),
          ],
        ],
      ),
    );
  }
}
