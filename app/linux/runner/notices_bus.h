#ifndef RUNNER_NOTICES_BUS_H_
#define RUNNER_NOTICES_BUS_H_

#include <gio/gio.h>

// Notifications by org.freedesktop.Notifications, and a count for launchers that
// show one. It knows nothing of Flutter or a window, so that it is tested against
// a service of the test's own (notices_test.cc).
struct NoticesBus;

// `token` lets the window be raised where the compositor asks for one; empty where
// none was given.
typedef void (*NoticesPressed)(gint64 id, const gchar* token, gpointer data);
typedef void (*NoticesThere)(gboolean there, gpointer data);

NoticesBus* notices_bus_new(GDBusConnection* bus, const gchar* desktop,
                            NoticesPressed pressed, gpointer data);
void notices_bus_free(NoticesBus* self);

// Whether something shows notifications, or would be started to.
void notices_bus_there(NoticesBus* self, NoticesThere there, gpointer data);

// Shown again under the same `id`, it takes the place of the one before.
void notices_bus_show(NoticesBus* self, gint64 id, const gchar* title,
                      const gchar* body, gboolean sound);
void notices_bus_withdraw(NoticesBus* self, gint64 id);
void notices_bus_badge(NoticesBus* self, gint64 n);

#endif  // RUNNER_NOTICES_BUS_H_
