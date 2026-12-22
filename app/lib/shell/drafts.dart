import 'dart:math';

import 'package:flutter/widgets.dart';

import '../patterns/ask_card.dart';

/// What a person is writing to one agent, and what went wrong with it. It outlives the part of the
/// window it is written in.
class Draft {
  final text = TextEditingController();
  final problem = ValueNotifier<String?>(null);
  String? _said, _key;

  /// The name that saying [s] has: the same one if it is said again because nobody answered, so that
  /// it is heard once.
  String keyFor(String s) {
    if (s != _said) _key = freshKey();
    _said = s;
    return _key!;
  }

  /// Adds to what is being written.
  void add(String more) {
    final was = text.text.trimRight();
    final all = was.isEmpty ? more : '$was\n\n$more';
    text.value = TextEditingValue(
      text: all,
      selection: TextSelection.collapsed(offset: all.length),
    );
  }

  /// It was heard: the same words again are said again.
  void heard() => _said = null;

  void dispose() {
    text.dispose();
    problem.dispose();
  }
}

/// A name nothing else has.
String freshKey() {
  final r = Random.secure();
  return [for (var i = 0; i < 16; i++) r.nextInt(256).toRadixString(16).padLeft(2, '0')].join();
}

/// The drafts of all agents, as long as the window is open.
class Drafts {
  final _all = <(String, String), Draft>{};

  /// Empty ones are forgotten first.
  static const most = 64, atAll = 256;

  Draft of(String session, String agent) {
    final d = _all.remove((session, agent)) ?? Draft();
    _all[(session, agent)] = d;
    if (_all.length > most) {
      final old = _all.entries.take(_all.length - 1);
      final drop =
          old.where((e) => e.value.text.text.isEmpty).firstOrNull ??
          (_all.length > atAll ? old.first : null);
      if (drop != null) {
        _all.remove(drop.key);
        // It may be on the screen for this frame still.
        WidgetsBinding.instance.addPostFrameCallback((_) => drop.value.dispose());
      }
    }
    return d;
  }

  /// What has been chosen of what an agent wants to know, by the question's name.
  final _asks = <String, AskDrafts>{};
  AskDrafts ask(String question, int parts) {
    final d = _asks.remove(question) ?? AskDrafts(parts);
    _asks[question] = d;
    if (_asks.length > most) _letGo(_asks.keys.first);
    return d;
  }

  AskDrafts? asked(String question) => _asks[question];

  /// It was answered, or put away.
  void done(String question) => _letGo(question);

  void _letGo(String question) {
    final d = _asks.remove(question);
    if (d == null) return;
    // It may be on the screen for this frame still.
    WidgetsBinding.instance.addPostFrameCallback((_) => d.dispose());
  }

  void dispose() {
    for (final d in _asks.values) {
      d.dispose();
    }
    for (final d in _all.values) {
      d.dispose();
    }
  }
}
