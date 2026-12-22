/// How much of accounts' plans is used, as the wire has it (`engine/crates/proto/src/quota.rs`).
library;

import 'proto.dart';

/// How long a window is.
enum WindowKind { session, week, month, other }

/// One window of a plan. What is null was never said.
class PlanWindow {
  const PlanWindow(
    this.id,
    this.name, {
    this.kind = WindowKind.other,
    this.used,
    this.resetsAt,
    this.minutes,
    this.reached = false,
    this.known = Known.reported,
    this.at = 0,
  });
  PlanWindow.decode(Json j)
    : id = j['id']! as String,
      name = j['name']! as String,
      kind = WindowKind.values.where((k) => k.name == j['kind']).firstOrNull ?? WindowKind.other,
      used = (j['used'] as num?)?.toDouble(),
      resetsAt = j['resets_at'] as int?,
      minutes = j['minutes'] as int?,
      reached = j['reached'] as bool? ?? false,
      known = Known.values.where((k) => k.name == j['provenance']).firstOrNull ?? Known.unknown,
      at = j['at'] as int? ?? 0;
  final String id, name;
  final WindowKind kind;

  /// 0 to 1.
  final double? used;

  /// Milliseconds since 1970: when it resets, and when all of this was said.
  final int? resetsAt;
  final int at;

  /// How long it is.
  final int? minutes;

  /// Nothing more is done until it resets.
  final bool reached;
  final Known known;
}

/// What is known of one account's plan. Without [connection]: the program's own sign-in.
class AccountLimits {
  const AccountLimits(this.harness, this.connection, this.windows);
  AccountLimits.decode(Json j)
    : harness = j['harness']! as String,
      connection = j['connection'] as String?,
      windows = [for (final w in j['windows']! as List<Object?>) PlanWindow.decode(w! as Json)];
  final String harness;
  final String? connection;
  final List<PlanWindow> windows;
}

/// What a run ended at, where its program named that.
class LimitStop {
  const LimitStop({this.window, this.resetsAt, this.billing = false});
  LimitStop.decode(Json j)
    : window = j['window'] as String?,
      resetsAt = j['resets_at'] as int?,
      billing = j['billing'] as bool? ?? false;

  /// [PlanWindow.name].
  final String? window;
  final int? resetsAt;

  /// The account cannot be billed: no waiting mends it.
  final bool billing;
}
