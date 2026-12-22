/// What was used and what it cost, added up over time: `engine/crates/proto/src/usage.rs`.
library;

import 'proto.dart';

/// What a row is of.
enum UsedBy { day, model, account, session }

/// One cost. Two of them are never added up: they differ in currency, in who is paid, or in how they
/// are known.
class UsedCost {
  const UsedCost(this.amount, this.currency, {this.paid = false, this.known = Known.reported});
  UsedCost.decode(Json j)
    : amount = (j['amount']! as num).toDouble(),
      currency = j['currency']! as String,
      paid = j['lane'] == 'key',
      known = Known.values.asNameMap()[j['provenance']] ?? Known.unknown;
  final double amount;
  final String currency;

  /// By use, with a key. Otherwise it is what the API would have charged.
  final bool paid;
  final Known known;
}

/// What was used in one day, of one model, on one account or in one session. A figure that is null
/// was told by nobody, and is not nothing.
class UsedRow {
  const UsedRow({
    this.key,
    this.harness,
    this.name,
    this.input,
    this.cacheRead,
    this.cacheWrite,
    this.output,
    this.reasoning,
    this.known,
    this.costs = const [],
    this.runs = 0,
    this.untold = 0,
    this.unpriced = 0,
  });
  UsedRow.decode(Json j)
    : key = j['key'] as String?,
      harness = j['harness'] as String?,
      name = j['name'] as String?,
      input = j['input'] as int?,
      cacheRead = j['cache_read'] as int?,
      cacheWrite = j['cache_write'] as int?,
      output = j['output'] as int?,
      reasoning = j['reasoning'] as int?,
      known = j['provenance'] == null
          ? null
          : Known.values.asNameMap()[j['provenance']] ?? Known.unknown,
      costs = [
        for (final c in j['costs'] as List<Object?>? ?? const []) UsedCost.decode(c! as Json),
      ],
      runs = j['runs'] as int? ?? 0,
      untold = j['untold'] as int? ?? 0,
      unpriced = j['unpriced'] as int? ?? 0;

  /// The day as `2026-12-22`, the model, the account or the session.
  final String? key;

  /// Of an account, the program that ran.
  final String? harness;

  /// Of a session, what it is called.
  final String? name;
  final int? input, cacheRead, cacheWrite, output;

  /// Of [output].
  final int? reasoning;

  /// The least certain of how the tokens are known.
  final Known? known;
  final List<UsedCost> costs;

  /// Runs that have ended, and of those how many of which nobody said the tokens, or a cost.
  final int runs, untold, unpriced;

  /// All tokens; null if nobody said any.
  int? get tokens {
    final all = [?input, ?cacheRead, ?cacheWrite, ?output];
    return all.isEmpty ? null : all.fold<int>(0, (a, b) => a + b);
  }
}

class UsedSum {
  const UsedSum(this.all, this.rows, {this.more = 0});
  UsedSum.decode(Json j)
    : all = UsedRow.decode(j['all']! as Json),
      rows = [for (final r in j['rows'] as List<Object?>? ?? const []) UsedRow.decode(r! as Json)],
      more = j['more'] as int? ?? 0;
  final UsedRow all;
  final List<UsedRow> rows;

  /// Rows there were beyond those.
  final int more;
}
