#include "notices.h"

#include <gtk/gtk.h>

#include <cstring>

#include "notices_bus.h"

namespace {

struct Notices {
  FlMethodChannel* channel;
  FlView* view;
  // Null where there is no session bus.
  NoticesBus* bus;
  gchar* token;
};

void notices_free(gpointer data, GClosure*) {
  Notices* self = static_cast<Notices*>(data);
  if (self->bus != nullptr) notices_bus_free(self->bus);
  g_object_unref(self->channel);
  g_free(self->token);
  g_free(self);
}

void pressed_cb(gint64 id, const gchar* token, gpointer data) {
  Notices* self = static_cast<Notices*>(data);
  g_free(self->token);
  self->token = g_strdup(token);
  g_autoptr(FlValue) args = fl_value_new_int(id);
  fl_method_channel_invoke_method(self->channel, "pressed", args, nullptr,
                                  nullptr, nullptr);
}

void raise(Notices* self) {
  GtkWidget* top = gtk_widget_get_toplevel(GTK_WIDGET(self->view));
  if (!GTK_IS_WINDOW(top)) return;
  if (self->token != nullptr && *self->token != '\0') {
    gtk_window_set_startup_id(GTK_WINDOW(top), self->token);
  }
  g_clear_pointer(&self->token, g_free);
  gtk_window_present(GTK_WINDOW(top));
}

void there_cb(gboolean there, gpointer data) {
  g_autoptr(FlMethodCall) call = FL_METHOD_CALL(data);
  g_autoptr(FlValue) said = fl_value_new_string(there ? "yes" : "none");
  fl_method_call_respond_success(call, said, nullptr);
}

const gchar* words(FlValue* map, const gchar* key) {
  FlValue* v = fl_value_lookup_string(map, key);
  return v != nullptr && fl_value_get_type(v) == FL_VALUE_TYPE_STRING
             ? fl_value_get_string(v)
             : "";
}

void call_cb(FlMethodChannel*, FlMethodCall* call, gpointer data) {
  Notices* self = static_cast<Notices*>(data);
  const gchar* what = fl_method_call_get_name(call);
  FlValue* args = fl_method_call_get_args(call);
  const gboolean number =
      args != nullptr && fl_value_get_type(args) == FL_VALUE_TYPE_INT;
  if (strcmp(what, "allowed") == 0 || strcmp(what, "ask") == 0) {
    // There is nobody to ask: what is shown is set where the desktop is.
    if (self->bus == nullptr) {
      there_cb(FALSE, g_object_ref(call));
    } else {
      notices_bus_there(self->bus, there_cb, g_object_ref(call));
    }
    return;
  }
  if (strcmp(what, "raise") == 0) {
    raise(self);
  } else if (self->bus == nullptr) {
    // Said by `allowed`.
  } else if (strcmp(what, "show") == 0 && args != nullptr &&
             fl_value_get_type(args) == FL_VALUE_TYPE_MAP) {
    FlValue* id = fl_value_lookup_string(args, "id");
    FlValue* sound = fl_value_lookup_string(args, "sound");
    if (id != nullptr && fl_value_get_type(id) == FL_VALUE_TYPE_INT) {
      notices_bus_show(self->bus, fl_value_get_int(id), words(args, "title"),
                       words(args, "body"),
                       sound != nullptr &&
                           fl_value_get_type(sound) == FL_VALUE_TYPE_BOOL &&
                           fl_value_get_bool(sound));
    }
  } else if (strcmp(what, "withdraw") == 0 && number) {
    notices_bus_withdraw(self->bus, fl_value_get_int(args));
  } else if (strcmp(what, "badge") == 0 && number) {
    notices_bus_badge(self->bus, fl_value_get_int(args));
  }
  fl_method_call_respond_success(call, nullptr, nullptr);
}

}  // namespace

void notices_register(FlView* view) {
  Notices* self = g_new0(Notices, 1);
  self->view = view;
  FlEngine* engine = fl_view_get_engine(view);
  g_autoptr(FlStandardMethodCodec) codec = fl_standard_method_codec_new();
  self->channel = fl_method_channel_new(fl_engine_get_binary_messenger(engine),
                                        "axiom/told", FL_METHOD_CODEC(codec));
  g_autoptr(GError) error = nullptr;
  g_autoptr(GDBusConnection) bus =
      g_bus_get_sync(G_BUS_TYPE_SESSION, nullptr, &error);
  if (bus != nullptr) {
    self->bus = notices_bus_new(bus, APPLICATION_ID, pressed_cb, self);
  }
  fl_method_channel_set_method_call_handler(self->channel, call_cb, self,
                                            nullptr);
  // It lives as long as the view does.
  g_signal_connect_data(view, "destroy", G_CALLBACK(+[](GtkWidget*, gpointer d) {
                          Notices* self = static_cast<Notices*>(d);
                          fl_method_channel_set_method_call_handler(
                              self->channel, nullptr, nullptr, nullptr);
                        }),
                        self, notices_free, static_cast<GConnectFlags>(0));
}
