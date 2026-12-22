import 'dart:async';

import 'package:flutter/widgets.dart';

import '../host/host_store.dart';
import '../host/proto.dart';
import '../patterns/model_name.dart';
import '../transcript/safe_text.dart';
import '../ui/overlay.dart';
import '../ui/tokens.dart';
import 'start.dart';

/// Where what the model for short texts is asked goes (PR-2): the provider, or the server's own
/// address, and through which account.
String textsGoTo(TextsModel m) =>
    '${m.url == null ? providerName(m.provider) : oneLine(literal(m.url!), 60)} '
    '(${oneLine(literal(m.name), 40)})';

/// Which model writes short texts (decision 0023), in Settings: none until its person chooses one,
/// and then what is sent where is said beside it.
class TextsChoice extends StatefulWidget {
  const TextsChoice(this.store, {super.key});
  final HostStore store;
  @override
  State<TextsChoice> createState() => _TextsChoiceState();
}

class _TextsChoiceState extends State<TextsChoice> {
  String? _problem;

  /// Accounts whose models were asked for here, once each.
  final _asked = <String>{};
  final _failed = <String, String>{};

  @override
  void initState() {
    super.initState();
    unawaited(widget.store.loadTexts().catchError((Object _) {}));
  }

  List<Connection> get _own => [
    for (final c in widget.store.own)
      if (!c.plan && c.problem == null) c,
  ];

  List<ModelInfo>? _of(Connection c) =>
      widget.store.modelsOf(c.id) ??
      widget.store.lists.where((l) => l.connection == c.id).firstOrNull?.models;

  void _ask() {
    for (final c in _own) {
      if (_of(c) != null || !_asked.add(c.id)) continue;
      unawaited(
        widget.store
            .models(c.id)
            .then<void>(
              (_) {},
              onError: (Object e) {
                if (mounted) setState(() => _failed[c.id] = wordsOf(e));
              },
            ),
      );
    }
  }

  Future<void> _choose((String, String)? v) async {
    setState(() => _problem = null);
    try {
      v == null ? await widget.store.textsOff() : await widget.store.chooseTexts(v.$1, v.$2);
    } on Object catch (e) {
      if (mounted) setState(() => _problem = wordsOf(e));
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.store,
    builder: (context, _) {
      final t = Ax.of(context), c = t.colors;
      final now = widget.store.texts, own = _own;
      if (own.isNotEmpty) scheduleMicrotask(_ask);
      final items = <AxMenuItem<(String, String)?>>[
        const AxMenuItem(null, 'Off'),
        for (final a in own)
          if (_of(a) case final all? when all.isNotEmpty)
            for (final m in all)
              AxMenuItem(
                (a.id, m.id),
                modelName(m.id, m.name),
                detail: oneLine(literal(a.name), 40),
                mark: markOf(a.provider, m.id),
              )
          else
            AxMenuItem(
              (a.id, ''),
              oneLine(literal(a.name), 40),
              enabled: false,
              why: _failed[a.id] == null ? 'Lists no models' : 'Its models could not be listed',
            ),
      ];
      final chosen = now == null ? null : (now.connection, now.model);
      final listed = items.any((i) => i.value == chosen);
      if (now != null && !listed) items.add(AxMenuItem(chosen, modelName(now.model)));
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text('Writes short texts', style: t.type.uiMedium),
                    Text(
                      now != null
                          ? 'A commit message when you ask for one. The diff of the files you chose '
                                'and the last subjects are sent to ${textsGoTo(now)}.'
                          : own.isEmpty
                          ? 'A commit message when you ask for one. Needs an account with a key, '
                                'or a server on this computer.'
                          : 'A commit message when you ask for one. Nothing is sent while it is off.',
                      style: t.type.label.ink(c.ink3),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 16),
              AxSelect<(String, String)?>(
                label: 'Writes short texts',
                named: false,
                items: items,
                value: chosen,
                onChanged: (v) => unawaited(_choose(v)),
              ),
            ],
          ),
          if (_problem case final p?)
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Semantics(
                liveRegion: true,
                child: Text(visible(p), style: t.type.label.ink(c.faultText)),
              ),
            ),
        ],
      );
    },
  );
}
