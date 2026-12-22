import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../transcript/safe_text.dart';
import '../ui/overlay.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// Whether the computer is kept awake while agents work, in Settings.
class AwakeChoice extends StatefulWidget {
  const AwakeChoice(this.store, {super.key});
  final HostStore store;
  @override
  State<AwakeChoice> createState() => _AwakeChoiceState();
}

class _AwakeChoiceState extends State<AwakeChoice> {
  Awake? _now;
  String? _problem;

  @override
  void initState() {
    super.initState();
    unawaited(_do(widget.store.awake));
  }

  Future<void> _do(Future<Awake> Function() f) async {
    try {
      final now = await f();
      if (mounted) {
        setState(() {
          _now = now;
          _problem = null;
        });
      }
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  @override
  Widget build(BuildContext context) {
    final t = Ax.of(context), c = t.colors;
    final now = _now;
    final problem =
        _problem ??
        (now != null && now.held == Held.unavailable && now.stay != StayAwake.never
            ? 'It could not be kept awake: ${now.why ?? ''}'
            : null);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Keep the computer awake', style: t.type.uiMedium),
                  Text(
                    'So that long work goes on while nobody is there. Not while agents only wait '
                    'for you, and not with the lid closed.',
                    style: t.type.label.ink(c.ink3),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 16),
            AxSelect<StayAwake>(
              label: 'Keep the computer awake',
              named: false,
              items: const [
                AxMenuItem(StayAwake.never, 'Off'),
                AxMenuItem(StayAwake.working, 'While agents work'),
                AxMenuItem(StayAwake.plugged, 'While plugged in', detail: 'and agents work'),
              ],
              value: now?.stay ?? StayAwake.never,
              onChanged: (v) => unawaited(_do(() => widget.store.stayAwake(v))),
            ),
          ],
        ),
        if (problem != null)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: Semantics(
              liveRegion: true,
              child: Text(oneLine(literal(problem), 300), style: t.type.label.ink(c.faultText)),
            ),
          ),
      ],
    );
  }
}
