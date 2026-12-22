import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/gone.dart';
import '../host/host_store.dart';
import '../host/proto.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/press.dart';
import '../ui/status.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'start.dart' show wordsOf;

/// Asks whether a session is to be deleted, says what goes and what stays, and then what the host
/// says is to be allowed first. The keyboard is on the key that changes nothing.
class DeleteSession extends StatefulWidget {
  const DeleteSession(
    this.store,
    this.session, {
    required this.onClose,
    required this.onGone,
    super.key,
  });
  final HostStore store;
  final SessionInfo session;
  final VoidCallback onClose, onGone;
  @override
  State<DeleteSession> createState() => _DeleteSessionState();
}

class _DeleteSessionState extends State<DeleteSession> {
  final _cancel = FocusNode(debugLabel: 'keep the session');
  bool _busy = false;
  Deleted? _asks;

  /// What has been allowed so far: it is not asked twice.
  bool _stop = false, _lose = false;
  String? _failed;

  @override
  void initState() {
    super.initState();
    _toCancel();
  }

  void _toCancel() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) _cancel.requestFocus();
  });

  @override
  void dispose() {
    _cancel.dispose();
    super.dispose();
  }

  Future<void> _delete() async {
    if (_busy) return;
    _stop |= _asks?.works ?? false;
    _lose |= _asks?.only.isNotEmpty ?? false;
    setState(() {
      _busy = true;
      _failed = null;
    });
    try {
      final x = widget.session;
      final d = await widget.store.delete(x.id, x.title, stop: _stop, lose: _lose);
      if (d.gone) {
        // Also if the window of this question has gone meanwhile.
        widget.onGone();
        if (mounted) widget.onClose();
        return;
      }
      if (mounted) setState(() => _asks = d);
    } on Object catch (e) {
      if (mounted) setState(() => _failed = 'Not deleted: ${wordsOf(e)}');
    }
    if (!mounted) return;
    setState(() => _busy = false);
    _toCancel();
  }

  void _leave() {
    // What has begun is not taken back by looking away.
    if (!_busy) widget.onClose();
  }

  static String _only(OnlyIn o) {
    final name = oneLine(literal(o.name), 40);
    return switch (o.files) {
      null => 'What is in $name’s copy only cannot be told. It will be lost.',
      1 => 'One file or folder is in $name’s copy only. It will be lost.',
      final n => '$n files or folders are in $name’s copy only. They will be lost.',
    };
  }

  String get _yes => switch (_asks) {
    Deleted(works: true) => 'Stop and delete',
    Deleted() => 'Delete all the same',
    null => 'Delete',
  };

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, asks = _asks;
    final title = 'Delete “${oneLine(widget.session.title, 80)}”?';
    return Stack(
      children: [
        Positioned.fill(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            excludeFromSemantics: true,
            onTap: _leave,
          ),
        ),
        Align(
          alignment: const Alignment(0, -.3),
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 440),
              child: CallbackShortcuts(
                bindings: {const SingleActivator(LogicalKeyboardKey.escape): _leave},
                child: FocusScope(
                  child: Semantics(
                    scopesRoute: true,
                    namesRoute: true,
                    explicitChildNodes: true,
                    label: title,
                    child: Surface(
                      c.overlay,
                      radius: AxRadius.card,
                      // However much there is to say, the keys are in sight.
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          Flexible(
                            child: SingleChildScrollView(
                              padding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
                              child: Column(
                                mainAxisSize: MainAxisSize.min,
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  ExcludeSemantics(
                                    child: Text(title, style: t.type.uiStrong.ink(c.ink1)),
                                  ),
                                  const SizedBox(height: 8),
                                  Text(
                                    'What was said and attached in it goes for good, with its agents’ copies of the '
                                    'folder and the data of their browsers. It cannot be undone.',
                                    style: t.type.ui.ink(c.ink2),
                                  ),
                                  const SizedBox(height: 8),
                                  Text(
                                    'What stays: the folder itself, the record of what was allowed, what '
                                    'Claude Code or Codex keep of their own, and backups.',
                                    style: t.type.label.ink(c.ink3),
                                  ),
                                  if (asks != null) ...[
                                    const SizedBox(height: 12),
                                    Semantics(
                                      container: true,
                                      liveRegion: true,
                                      child: Column(
                                        children: [
                                          if (asks.works)
                                            _first(
                                              t,
                                              'Agents are at work in it. They will be stopped.',
                                            ),
                                          for (final o in asks.only.take(6)) _first(t, _only(o)),
                                          if (asks.only.length > 6)
                                            _first(
                                              t,
                                              '${asks.only.length - 6} more agents have such.',
                                            ),
                                        ],
                                      ),
                                    ),
                                  ],
                                  if (_failed case final f?) ...[
                                    const SizedBox(height: 12),
                                    Semantics(
                                      liveRegion: true,
                                      child: Text(visible(f), style: t.type.ui.ink(c.faultText)),
                                    ),
                                  ],
                                ],
                              ),
                            ),
                          ),
                          Padding(
                            padding: const EdgeInsets.all(16),
                            // A second press of the first key is no yes to what came after it.
                            child: Settle(
                              stamp: (asks, _failed),
                              fresh: true,
                              child: Wrap(
                                spacing: 8,
                                runSpacing: 8,
                                alignment: WrapAlignment.end,
                                children: [
                                  AxButton(
                                    label: 'Cancel',
                                    tone: AxTone.quiet,
                                    focusNode: _cancel,
                                    onPressed: _busy ? null : _leave,
                                  ),
                                  AxButton(
                                    label: _busy ? 'Deleting' : _yes,
                                    tone: AxTone.primary,
                                    onPressed: _busy ? null : _delete,
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }

  static Widget _first(AxTheme t, String words) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 3),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        const Padding(
          padding: EdgeInsets.only(top: 6),
          child: ExcludeSemantics(child: AxLamp(AgentState.asking)),
        ),
        const SizedBox(width: 10),
        Expanded(child: Text(words, style: t.type.ui.ink(t.colors.ink1))),
      ],
    ),
  );
}
