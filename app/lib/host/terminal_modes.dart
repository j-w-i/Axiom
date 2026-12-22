/// What a program in a terminal asks of the mouse (`engine/crates/proto/src/terminal.rs`).
enum Mouse {
  none,
  press,

  /// Presses and releases.
  release,

  /// Those, and moves with a button held.
  drag,

  /// Those, and every move.
  motion;

  static Mouse of(Object? j) => values.where((m) => m.name == j).firstOrNull ?? none;
}
