// The notifications of the Linux window against a service of this test's own, on a
// bus of its own: nothing is shown on anybody's desktop. Built and run by
// scripts/notices_test.sh.
#include "notices_bus.h"

#include <string>
#include <vector>

namespace {

const gchar kXml[] =
    "<node><interface name='org.freedesktop.Notifications'>"
    "<method name='GetCapabilities'><arg type='as' direction='out'/></method>"
    "<method name='Notify'>"
    "<arg type='s' direction='in'/><arg type='u' direction='in'/>"
    "<arg type='s' direction='in'/><arg type='s' direction='in'/>"
    "<arg type='s' direction='in'/><arg type='as' direction='in'/>"
    "<arg type='a{sv}' direction='in'/><arg type='i' direction='in'/>"
    "<arg type='u' direction='out'/></method>"
    "<method name='CloseNotification'><arg type='u' direction='in'/></method>"
    "</interface></node>";

GDBusConnection* connect(GTestDBus* bus) {
  g_autoptr(GError) error = nullptr;
  GDBusConnection* c = g_dbus_connection_new_for_address_sync(
      g_test_dbus_get_bus_address(bus),
      static_cast<GDBusConnectionFlags>(
          G_DBUS_CONNECTION_FLAGS_AUTHENTICATION_CLIENT |
          G_DBUS_CONNECTION_FLAGS_MESSAGE_BUS_CONNECTION),
      nullptr, nullptr, &error);
  g_assert_no_error(error);
  return c;
}

// The bus, a service on it, and what that has heard.
struct Fixture {
  GTestDBus* bus;
  GDBusConnection* theirs;
  GDBusConnection* ours;
  GDBusNodeInfo* node;
  guint name = 0;
  NoticesBus* notices;
  std::vector<std::string> heard;
  std::vector<std::string> pressed;
  bool markup = true;
  bool refuses = false;
  // Answers only when it is told to.
  bool slow = false;
  std::vector<GDBusMethodInvocation*> waiting;
  guint32 next = 40;

  Fixture() {
    bus = g_test_dbus_new(G_TEST_DBUS_NONE);
    g_test_dbus_up(bus);
    theirs = connect(bus);
    ours = connect(bus);
    node = g_dbus_node_info_new_for_xml(kXml, nullptr);
    notices = notices_bus_new(
        ours, "dev.axiom.axiom",
        [](gint64 id, const gchar* token, gpointer d) {
          static_cast<Fixture*>(d)->pressed.push_back(std::to_string(id) + " " +
                                                      token);
        },
        this);
  }
  ~Fixture() {
    if (notices != nullptr) notices_bus_free(notices);
    if (name != 0) g_bus_unown_name(name);
    settle();
    g_dbus_node_info_unref(node);
    g_dbus_connection_close_sync(theirs, nullptr, nullptr);
    g_dbus_connection_close_sync(ours, nullptr, nullptr);
    g_object_unref(theirs);
    g_object_unref(ours);
    g_test_dbus_down(bus);
    g_object_unref(bus);
  }

  void serve() {
    static const GDBusInterfaceVTable table = {on_call, nullptr, nullptr, {}};
    g_autoptr(GError) error = nullptr;
    g_dbus_connection_register_object(theirs, "/org/freedesktop/Notifications",
                                      node->interfaces[0], &table, this,
                                      nullptr, &error);
    g_assert_no_error(error);
    name = g_bus_own_name_on_connection(
        theirs, "org.freedesktop.Notifications", G_BUS_NAME_OWNER_FLAGS_NONE,
        nullptr, nullptr, nullptr, nullptr);
    settle();
  }

  static void on_call(GDBusConnection*, const gchar*, const gchar*,
                      const gchar*, const gchar* what, GVariant* args,
                      GDBusMethodInvocation* call, gpointer data) {
    Fixture* f = static_cast<Fixture*>(data);
    if (g_str_equal(what, "GetCapabilities")) {
      GVariantBuilder all;
      g_variant_builder_init(&all, G_VARIANT_TYPE("as"));
      g_variant_builder_add(&all, "s", "body");
      if (f->markup) g_variant_builder_add(&all, "s", "body-markup");
      g_dbus_method_invocation_return_value(call,
                                            g_variant_new("(as)", &all));
    } else if (g_str_equal(what, "Notify")) {
      const gchar *app, *icon, *title, *body;
      guint32 of;
      gint until;
      g_autofree const gchar** acts = nullptr;
      g_autoptr(GVariant) hints = nullptr;
      g_variant_get(args, "(&su&s&s&s^a&s@a{sv}i)", &app, &of, &icon, &title,
                    &body, &acts, &hints, &until);
      gboolean quiet = FALSE;
      const gchar* sound = "";
      const gchar* entry = "";
      g_variant_lookup(hints, "suppress-sound", "b", &quiet);
      g_variant_lookup(hints, "sound-name", "&s", &sound);
      g_variant_lookup(hints, "desktop-entry", "&s", &entry);
      g_assert_cmpstr(app, ==, "Axiom");
      g_assert_cmpstr(entry, ==, "dev.axiom.axiom");
      // A press opens; there is no other act, and none that allows anything.
      g_assert_cmpuint(g_strv_length(const_cast<gchar**>(acts)), ==, 2);
      g_assert_cmpstr(acts[0], ==, "default");
      f->heard.push_back("show " + std::to_string(of) + " " + title + "|" +
                         body + (quiet ? "|quiet" : "|") + sound);
      if (f->refuses) {
        g_dbus_method_invocation_return_dbus_error(call, "x.No", "no");
      } else if (f->slow) {
        f->waiting.push_back(call);
      } else {
        f->answer(call, of);
      }
    } else {
      guint32 of;
      g_variant_get(args, "(u)", &of);
      f->heard.push_back("close " + std::to_string(of));
      g_dbus_method_invocation_return_value(call, nullptr);
      f->say("NotificationClosed", g_variant_new("(uu)", of, 3));
    }
  }

  void answer(GDBusMethodInvocation* call, guint32 of = 0) {
    g_dbus_method_invocation_return_value(
        call, g_variant_new("(u)", of != 0 ? of : ++next));
  }

  void say(const gchar* signal, GVariant* args) {
    g_dbus_connection_emit_signal(theirs, nullptr,
                                  "/org/freedesktop/Notifications",
                                  "org.freedesktop.Notifications", signal, args,
                                  nullptr);
  }

  // Until everything that was sent has come, in both directions.
  void settle() {
    for (int i = 0; i < 4; i++) {
      g_dbus_connection_flush_sync(ours, nullptr, nullptr);
      g_dbus_connection_flush_sync(theirs, nullptr, nullptr);
      const gint64 until = g_get_monotonic_time() + 30 * 1000;
      while (g_get_monotonic_time() < until) {
        g_main_context_iteration(nullptr, FALSE);
        g_usleep(200);
      }
    }
  }

  std::string take(std::vector<std::string>* of) {
    settle();
    std::string all;
    for (const auto& s : *of) all += (all.empty() ? "" : "; ") + s;
    of->clear();
    return all;
  }
};

void expect(const std::string& got, const gchar* want) {
  g_assert_cmpstr(got.c_str(), ==, want);
}

void shows_and_takes_back() {
  Fixture f;
  f.serve();
  notices_bus_show(f.notices, 0, "Ada asks", "a <b>&</b> c", FALSE);
  notices_bus_show(f.notices, 1, "Ben failed", "", TRUE);
  expect(f.take(&f.heard),
         "show 0 Ada asks|a &lt;b&gt;&amp;&lt;/b&gt; c|quiet; "
         "show 0 Ben failed||message-new-instant");
  // The same again takes its place.
  notices_bus_show(f.notices, 1, "2 agents need you", "", FALSE);
  expect(f.take(&f.heard), "show 42 2 agents need you||quiet");
  notices_bus_withdraw(f.notices, 0);
  notices_bus_withdraw(f.notices, 0);
  notices_bus_withdraw(f.notices, 7);
  expect(f.take(&f.heard), "close 41");
}

void plain_where_no_markup_is_read() {
  Fixture f;
  f.markup = false;
  f.serve();
  notices_bus_show(f.notices, 0, "Ada asks", "R&D", FALSE);
  expect(f.take(&f.heard), "show 0 Ada asks|R&D|quiet");
}

void a_press_leads_to_what_was_shown() {
  Fixture f;
  f.serve();
  notices_bus_show(f.notices, 5, "Ada asks", "", FALSE);
  f.take(&f.heard);
  // Another program's.
  f.say("ActionInvoked", g_variant_new("(us)", 3, "default"));
  expect(f.take(&f.pressed), "");
  f.say("ActivationToken", g_variant_new("(us)", 41, "tok"));
  f.say("ActionInvoked", g_variant_new("(us)", 41, "default"));
  expect(f.take(&f.pressed), "5 tok");
  f.say("ActionInvoked", g_variant_new("(us)", 41, "default"));
  expect(f.take(&f.pressed), "5 ");
  // Closed by its person: it leads nowhere, and is not closed again.
  f.say("NotificationClosed", g_variant_new("(uu)", 41, 2));
  f.settle();
  f.say("ActionInvoked", g_variant_new("(us)", 41, "default"));
  expect(f.take(&f.pressed), "");
  notices_bus_withdraw(f.notices, 5);
  expect(f.take(&f.heard), "");
}

void taken_back_before_it_was_shown() {
  Fixture f;
  f.slow = true;
  f.serve();
  notices_bus_show(f.notices, 0, "Ada asks", "", FALSE);
  expect(f.take(&f.heard), "show 0 Ada asks||quiet");
  notices_bus_show(f.notices, 0, "Ada failed", "", FALSE);
  f.settle();
  expect(f.take(&f.heard), "");
  f.answer(f.waiting[0]);
  expect(f.take(&f.heard), "show 41 Ada failed||quiet");
  notices_bus_withdraw(f.notices, 0);
  expect(f.take(&f.heard), "");
  f.answer(f.waiting[1], 41);
  expect(f.take(&f.heard), "close 41");
}

void who_refuses_is_asked_again() {
  Fixture f;
  f.refuses = true;
  f.serve();
  g_test_expect_message(nullptr, G_LOG_LEVEL_WARNING, "*was not shown*");
  notices_bus_show(f.notices, 0, "Ada asks", "", FALSE);
  f.settle();
  g_test_assert_expected_messages();
  f.refuses = false;
  f.heard.clear();
  notices_bus_show(f.notices, 1, "Ben asks", "", FALSE);
  expect(f.take(&f.heard), "show 0 Ben asks||quiet");
}

void says_whether_anybody_shows_it() {
  Fixture f;
  int there = -1;
  auto said = [](gboolean yes, gpointer d) { *static_cast<int*>(d) = yes; };
  notices_bus_there(f.notices, said, &there);
  f.settle();
  g_assert_cmpint(there, ==, 0);
  f.serve();
  notices_bus_there(f.notices, said, &there);
  f.settle();
  g_assert_cmpint(there, ==, 1);
}

void a_count_for_the_launcher() {
  Fixture f;
  std::string got;
  const guint sub = g_dbus_connection_signal_subscribe(
      f.theirs, nullptr, "com.canonical.Unity.LauncherEntry", "Update", nullptr,
      nullptr, G_DBUS_SIGNAL_FLAGS_NONE,
      [](GDBusConnection*, const gchar*, const gchar*, const gchar*,
         const gchar*, GVariant* args, gpointer d) {
        const gchar* uri;
        g_autoptr(GVariant) props = nullptr;
        g_variant_get(args, "(&s@a{sv})", &uri, &props);
        gint64 n = -1;
        gboolean shown = FALSE;
        g_variant_lookup(props, "count", "x", &n);
        g_variant_lookup(props, "count-visible", "b", &shown);
        *static_cast<std::string*>(d) +=
            std::string(uri) + " " + std::to_string(n) + (shown ? " " : " no ");
      },
      &got, nullptr);
  f.settle();
  notices_bus_badge(f.notices, 3);
  notices_bus_badge(f.notices, 0);
  f.settle();
  g_dbus_connection_signal_unsubscribe(f.theirs, sub);
  expect(got,
         "application://dev.axiom.axiom.desktop 3 "
         "application://dev.axiom.axiom.desktop 0 no ");
}

void what_it_showed_goes_with_it() {
  Fixture f;
  f.serve();
  notices_bus_show(f.notices, 0, "Ada asks", "", FALSE);
  f.take(&f.heard);
  f.slow = true;
  notices_bus_show(f.notices, 1, "Ben asks", "", FALSE);
  f.take(&f.heard);
  notices_bus_free(f.notices);
  f.notices = nullptr;
  // An answer that comes too late reaches nobody.
  f.answer(f.waiting[0]);
  expect(f.take(&f.heard), "close 41");
}

}  // namespace

int main(int argc, char** argv) {
  g_test_init(&argc, &argv, nullptr);
  g_test_add_func("/notices/shows-and-takes-back", shows_and_takes_back);
  g_test_add_func("/notices/plain", plain_where_no_markup_is_read);
  g_test_add_func("/notices/press", a_press_leads_to_what_was_shown);
  g_test_add_func("/notices/before", taken_back_before_it_was_shown);
  g_test_add_func("/notices/refuses", who_refuses_is_asked_again);
  g_test_add_func("/notices/there", says_whether_anybody_shows_it);
  g_test_add_func("/notices/count", a_count_for_the_launcher);
  g_test_add_func("/notices/ends", what_it_showed_goes_with_it);
  return g_test_run();
}
