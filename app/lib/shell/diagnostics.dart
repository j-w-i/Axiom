import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/session_panel.dart';
import '../transcript/safe_text.dart';
import '../ui/controls.dart';
import '../ui/icons.dart';
import '../ui/surface.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// How the host is, in Settings: what is wrong and what to do, and the report as it would be copied,
/// to be read before it is. Asked for when somebody looks.
class DiagnosticsPart extends StatefulWidget {
  const DiagnosticsPart(this.store, {super.key});
  final HostStore store;
  @override
  State<DiagnosticsPart> createState() => _DiagnosticsPartState();
}

class _DiagnosticsPartState extends State<DiagnosticsPart> {
  bool _open = false, _copied = false;
  Report? _report;
  String? _problem;

  Future<void> _ask() async {
    try {
      final r = await widget.store.report();
      if (mounted) {
        setState(() {
          _report = r;
          _problem = null;
          _copied = false;
        });
      }
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  void _fold() {
    setState(() => _open = !_open);
    if (_open) unawaited(_ask());
  }

  Future<void> _copy(String text) async {
    await Clipboard.setData(ClipboardData(text: text));
    if (mounted) setState(() => _copied = true);
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors, r = _report;
    // What is shown is what is copied.
    final text = r == null ? '' : visible(r.text);
    Widget line(AxIcon icon, Color color, String words) => Padding(
      padding: const EdgeInsets.only(bottom: 6),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: AxGlyph(icon, color: color),
          ),
          const SizedBox(width: 8),
          Expanded(child: Text(words, style: t.type.ui)),
        ],
      ),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        PanelHeading('Diagnostics', null, folded: !_open, onFold: _fold),
        if (_open)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: AxSpace.card),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Semantics(
                  liveRegion: true,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (_problem case final p?)
                        line(AxIcon.warn, c.faultText, oneLine(visible(p), 300))
                      else if (r == null)
                        Text('Asking the host', style: t.type.label.ink(c.ink3))
                      else if (r.wrong.isEmpty)
                        line(AxIcon.check, c.doneText, 'All is well.')
                      else
                        for (final w in r.wrong)
                          line(AxIcon.warn, c.attentionText, oneLine(visible(w), 600)),
                    ],
                  ),
                ),
                if (r != null || _problem != null)
                  Wrap(
                    spacing: 8,
                    runSpacing: 8,
                    children: [
                      if (r != null)
                        AxButton(
                          label: _copied ? 'Copied' : 'Copy report',
                          onPressed: () => unawaited(_copy(text)),
                        ),
                      AxButton(
                        label: 'Refresh',
                        tone: AxTone.quiet,
                        onPressed: () => unawaited(_ask()),
                      ),
                    ],
                  ),
                if (r != null) ...[
                  const SizedBox(height: 10),
                  Text(
                    'This is all that is copied. No title, prompt or folder of yours is in it, and '
                    'nothing is sent anywhere.',
                    style: t.type.label.ink(c.ink3),
                  ),
                  const SizedBox(height: 8),
                  Surface(
                    c.block,
                    radius: AxRadius.key,
                    child: Padding(
                      padding: const EdgeInsets.symmetric(horizontal: AxSpace.card, vertical: 10),
                      child: Text(text.trimRight(), style: t.type.codeSmall.ink(c.ink2)),
                    ),
                  ),
                ],
              ],
            ),
          ),
      ],
    );
  }
}
