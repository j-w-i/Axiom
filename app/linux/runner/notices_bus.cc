#include "notices_bus.h"

namespace {

const gchar kName[] = "org.freedesktop.Notifications";
const gchar kPath[] = "/org/freedesktop/Notifications";
// How long the service may take. It is started if it is not there.
const gint kPatience = 5000;

// One that was asked for.
struct Shown {
  // The service's own number; 0 until it has said it.
  guint32 number;
  // Asked for again, or taken back, before it had: done once it has.
  gboolean busy;
  gboolean gone;
  gchar* title;
  gchar* body;
  gboolean sound;
};

void shown_free(gpointer data) {
  Shown* s = static_cast<Shown*>(data);
  g_free(s->title);
  g_free(s->body);
  g_free(s);
}

struct Call {
  NoticesBus* self;
  gint64 id;
};

}  // namespace

struct NoticesBus {
  GDBusConnection* bus;
  gchar* desktop;
  NoticesPressed pressed;
  gpointer data;
  GCancellable* over;
  // By our own number.
  GHashTable* shown;
  guint signals;
  // Whether what a body says is read as markup: -1 until the service has said.
  gint markup;
  gboolean asking;
  // Came just before a press, for the same one.
  guint32 token_of;
  gchar* token;
};

namespace {

void send(NoticesBus* self, gint64 id, Shown* s);

Shown* by_number(NoticesBus* self, guint32 number, gint64* id) {
  GHashTableIter it;
  gpointer key, value;
  g_hash_table_iter_init(&it, self->shown);
  while (g_hash_table_iter_next(&it, &key, &value)) {
    Shown* s = static_cast<Shown*>(value);
    if (number != 0 && s->number == number) {
      *id = *static_cast<gint64*>(key);
      return s;
    }
  }
  return nullptr;
}

void close(NoticesBus* self, guint32 number) {
  g_dbus_connection_call(self->bus, kName, kPath, kName, "CloseNotification",
                         g_variant_new("(u)", number), nullptr,
                         G_DBUS_CALL_FLAGS_NO_AUTO_START, kPatience, nullptr,
                         nullptr, nullptr);
}

void sent_cb(GObject* source, GAsyncResult* result, gpointer data) {
  Call* call = static_cast<Call*>(data);
  g_autoptr(GError) error = nullptr;
  g_autoptr(GVariant) said = g_dbus_connection_call_finish(
      G_DBUS_CONNECTION(source), result, &error);
  // Cancelled: `self` is no more.
  if (g_error_matches(error, G_IO_ERROR, G_IO_ERROR_CANCELLED)) {
    g_free(call);
    return;
  }
  NoticesBus* self = call->self;
  const gint64 id = call->id;
  g_free(call);
  Shown* s = static_cast<Shown*>(g_hash_table_lookup(self->shown, &id));
  if (s == nullptr) return;
  s->busy = FALSE;
  if (said == nullptr) {
    g_warning("a notification was not shown: %s", error->message);
    g_hash_table_remove(self->shown, &id);
    return;
  }
  g_variant_get(said, "(u)", &s->number);
  if (s->gone) {
    close(self, s->number);
    g_hash_table_remove(self->shown, &id);
  } else if (s->title != nullptr) {
    // It was asked for again meanwhile.
    send(self, id, s);
  }
}

void send(NoticesBus* self, gint64 id, Shown* s) {
  s->busy = TRUE;
  g_autofree gchar* title = g_steal_pointer(&s->title);
  g_autofree gchar* plain = g_steal_pointer(&s->body);
  // A name is no markup, whatever is in it.
  g_autofree gchar* body = self->markup == 1 ? g_markup_escape_text(plain, -1)
                                             : g_strdup(plain);
  GVariantBuilder acts, hints;
  g_variant_builder_init(&acts, G_VARIANT_TYPE("as"));
  g_variant_builder_add(&acts, "s", "default");
  g_variant_builder_add(&acts, "s", "Open");
  g_variant_builder_init(&hints, G_VARIANT_TYPE("a{sv}"));
  g_variant_builder_add(&hints, "{sv}", "desktop-entry",
                        g_variant_new_string(self->desktop));
  if (s->sound) {
    g_variant_builder_add(&hints, "{sv}", "sound-name",
                          g_variant_new_string("message-new-instant"));
  } else {
    g_variant_builder_add(&hints, "{sv}", "suppress-sound",
                          g_variant_new_boolean(TRUE));
  }
  Call* call = g_new0(Call, 1);
  call->self = self;
  call->id = id;
  g_dbus_connection_call(
      self->bus, kName, kPath, kName, "Notify",
      g_variant_new("(susssasa{sv}i)", "Axiom", s->number, "", title, body,
                    &acts, &hints, -1),
      G_VARIANT_TYPE("(u)"), G_DBUS_CALL_FLAGS_NONE, kPatience, self->over,
      sent_cb, call);
}

// Those that waited until it was known how to write a body.
void send_waiting(NoticesBus* self) {
  GHashTableIter it;
  gpointer key, value;
  g_hash_table_iter_init(&it, self->shown);
  while (g_hash_table_iter_next(&it, &key, &value)) {
    Shown* s = static_cast<Shown*>(value);
    if (!s->busy && s->title != nullptr) {
      send(self, *static_cast<gint64*>(key), s);
    }
  }
}

void can_cb(GObject* source, GAsyncResult* result, gpointer data) {
  g_autoptr(GError) error = nullptr;
  g_autoptr(GVariant) said = g_dbus_connection_call_finish(
      G_DBUS_CONNECTION(source), result, &error);
  if (g_error_matches(error, G_IO_ERROR, G_IO_ERROR_CANCELLED)) return;
  NoticesBus* self = static_cast<NoticesBus*>(data);
  self->asking = FALSE;
  // One that does not say is taken to read markup, as most do.
  self->markup = 1;
  if (said != nullptr) {
    g_autofree const gchar** all = nullptr;
    g_variant_get(said, "(^a&s)", &all);
    self->markup = g_strv_contains(all, "body-markup") ? 1 : 0;
  }
  send_waiting(self);
}

void signal_cb(GDBusConnection*, const gchar*, const gchar*, const gchar*,
               const gchar* name, GVariant* args, gpointer data) {
  NoticesBus* self = static_cast<NoticesBus*>(data);
  guint32 number = 0;
  gint64 id = 0;
  if (g_str_equal(name, "NotificationClosed") &&
      g_variant_is_of_type(args, G_VARIANT_TYPE("(uu)"))) {
    g_variant_get(args, "(uu)", &number, nullptr);
    Shown* s = by_number(self, number, &id);
    // One that is being shown again is a new one.
    if (s != nullptr && s->busy) {
      s->number = 0;
    } else if (s != nullptr) {
      g_hash_table_remove(self->shown, &id);
    }
  } else if (g_str_equal(name, "ActivationToken") &&
             g_variant_is_of_type(args, G_VARIANT_TYPE("(us)"))) {
    g_free(self->token);
    g_variant_get(args, "(us)", &self->token_of, &self->token);
  } else if (g_str_equal(name, "ActionInvoked") &&
             g_variant_is_of_type(args, G_VARIANT_TYPE("(us)"))) {
    g_variant_get(args, "(u&s)", &number, nullptr);
    // Others' are told to everybody.
    if (by_number(self, number, &id) == nullptr) return;
    const gboolean its = self->token != nullptr && self->token_of == number;
    g_autofree gchar* token = g_steal_pointer(&self->token);
    self->pressed(id, its ? token : "", self->data);
  }
}

struct There {
  NoticesThere there;
  gpointer data;
};

void startable_cb(GObject* source, GAsyncResult* result, gpointer data) {
  There* t = static_cast<There*>(data);
  g_autoptr(GError) error = nullptr;
  g_autoptr(GVariant) said = g_dbus_connection_call_finish(
      G_DBUS_CONNECTION(source), result, &error);
  gboolean there = FALSE;
  if (said != nullptr) {
    g_autofree const gchar** all = nullptr;
    g_variant_get(said, "(^a&s)", &all);
    there = g_strv_contains(all, kName);
  }
  t->there(there, t->data);
  g_free(t);
}

void owned_cb(GObject* source, GAsyncResult* result, gpointer data) {
  There* t = static_cast<There*>(data);
  g_autoptr(GVariant) said = g_dbus_connection_call_finish(
      G_DBUS_CONNECTION(source), result, nullptr);
  gboolean there = FALSE;
  if (said != nullptr) g_variant_get(said, "(b)", &there);
  if (there) {
    t->there(TRUE, t->data);
    g_free(t);
    return;
  }
  g_dbus_connection_call(G_DBUS_CONNECTION(source), "org.freedesktop.DBus",
                         "/org/freedesktop/DBus", "org.freedesktop.DBus",
                         "ListActivatableNames", nullptr,
                         G_VARIANT_TYPE("(as)"), G_DBUS_CALL_FLAGS_NONE,
                         kPatience, nullptr, startable_cb, t);
}

}  // namespace

NoticesBus* notices_bus_new(GDBusConnection* bus, const gchar* desktop,
                            NoticesPressed pressed, gpointer data) {
  NoticesBus* self = g_new0(NoticesBus, 1);
  self->bus = G_DBUS_CONNECTION(g_object_ref(bus));
  self->desktop = g_strdup(desktop);
  self->pressed = pressed;
  self->data = data;
  self->over = g_cancellable_new();
  self->markup = -1;
  self->shown =
      g_hash_table_new_full(g_int64_hash, g_int64_equal, g_free, shown_free);
  self->signals = g_dbus_connection_signal_subscribe(
      bus, kName, kName, nullptr, kPath, nullptr, G_DBUS_SIGNAL_FLAGS_NONE,
      signal_cb, self, nullptr);
  return self;
}

void notices_bus_free(NoticesBus* self) {
  // What it showed leads nowhere any more.
  GHashTableIter it;
  gpointer value;
  g_hash_table_iter_init(&it, self->shown);
  while (g_hash_table_iter_next(&it, nullptr, &value)) {
    Shown* s = static_cast<Shown*>(value);
    if (s->number != 0) close(self, s->number);
  }
  g_dbus_connection_signal_unsubscribe(self->bus, self->signals);
  g_cancellable_cancel(self->over);
  g_object_unref(self->over);
  g_hash_table_unref(self->shown);
  g_free(self->token);
  g_free(self->desktop);
  g_object_unref(self->bus);
  g_free(self);
}

void notices_bus_there(NoticesBus* self, NoticesThere there, gpointer data) {
  There* t = g_new0(There, 1);
  t->there = there;
  t->data = data;
  g_dbus_connection_call(self->bus, "org.freedesktop.DBus",
                         "/org/freedesktop/DBus", "org.freedesktop.DBus",
                         "NameHasOwner", g_variant_new("(s)", kName),
                         G_VARIANT_TYPE("(b)"), G_DBUS_CALL_FLAGS_NONE,
                         kPatience, nullptr, owned_cb, t);
}

void notices_bus_show(NoticesBus* self, gint64 id, const gchar* title,
                      const gchar* body, gboolean sound) {
  Shown* s = static_cast<Shown*>(g_hash_table_lookup(self->shown, &id));
  if (s == nullptr) {
    s = g_new0(Shown, 1);
    g_hash_table_insert(self->shown, g_memdup2(&id, sizeof id), s);
  }
  g_free(s->title);
  g_free(s->body);
  s->title = g_strdup(title);
  s->body = g_strdup(body);
  s->sound = sound;
  s->gone = FALSE;
  if (s->busy) return;
  if (self->markup >= 0) {
    send(self, id, s);
  } else if (!self->asking) {
    self->asking = TRUE;
    g_dbus_connection_call(self->bus, kName, kPath, kName, "GetCapabilities",
                           nullptr, G_VARIANT_TYPE("(as)"),
                           G_DBUS_CALL_FLAGS_NONE, kPatience, self->over,
                           can_cb, self);
  }
}

void notices_bus_withdraw(NoticesBus* self, gint64 id) {
  Shown* s = static_cast<Shown*>(g_hash_table_lookup(self->shown, &id));
  if (s == nullptr) return;
  if (s->busy) {
    s->gone = TRUE;
    return;
  }
  if (s->number != 0) close(self, s->number);
  g_hash_table_remove(self->shown, &id);
}

void notices_bus_badge(NoticesBus* self, gint64 n) {
  g_autofree gchar* uri =
      g_strdup_printf("application://%s.desktop", self->desktop);
  GVariantBuilder props;
  g_variant_builder_init(&props, G_VARIANT_TYPE("a{sv}"));
  g_variant_builder_add(&props, "{sv}", "count", g_variant_new_int64(n));
  g_variant_builder_add(&props, "{sv}", "count-visible",
                        g_variant_new_boolean(n > 0));
  // Heard by the launchers that show a count, and by nobody else.
  g_dbus_connection_emit_signal(self->bus, nullptr, "/dev/axiom/axiom",
                                "com.canonical.Unity.LauncherEntry", "Update",
                                g_variant_new("(sa{sv})", uri, &props),
                                nullptr);
}
