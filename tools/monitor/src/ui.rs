//! GTK window for the standalone System Monitor. Charts are drawn through the
//! GTK snapshot API; refreshing runs only while the window is visible and
//! focused, at a configurable interval.

use std::cell::{Cell, RefCell};
use std::process::ExitCode;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;
use gtk::graphene;
use gtk::subclass::prelude::*;
use gtk4 as gtk;
use ittai_monitor_logic::collect::{Collector, ProcessInfo, SystemSnapshot};
use ittai_monitor_logic::process::{
    EndSignal, ProcessSort, can_end_process, end_process, filter_processes, format_bytes,
    format_rate, sort_processes,
};
use ittai_plugin_sdk::{
    ThemeManager, ToolWindow, capability_notice, load_theme_state, tr, watch_theme,
};
use libadwaita as adw;

use adw::prelude::*;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct BarChart {
        pub values: RefCell<Vec<f64>>,
        pub color: Cell<(f32, f32, f32)>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for BarChart {
        const NAME: &'static str = "IttaiMonitorBarChart";
        type Type = super::BarChart;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for BarChart {}

    impl WidgetImpl for BarChart {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (280, 900, -1, -1),
                _ => (70, 120, -1, -1),
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let width = f64::from(self.obj().width());
            let height = f64::from(self.obj().height());
            if width <= 0.0 || height <= 0.0 {
                return;
            }
            let background = graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            snapshot.append_color(&gtk::gdk::RGBA::new(0.5, 0.5, 0.5, 0.10), &background);
            let (red, green, blue) = self.color.get();
            let color = gtk::gdk::RGBA::new(red, green, blue, 0.85);
            let values = self.values.borrow();
            if values.is_empty() {
                return;
            }
            let slot = width / values.len() as f64;
            let gap = if slot > 4.0 { slot * 0.15 } else { 0.0 };
            let bar_width = (slot - gap).max(1.0);
            for (index, value) in values.iter().enumerate() {
                let fraction = (value / 100.0).clamp(0.0, 1.0);
                let bar_height = (fraction * (height - 4.0)).max(1.0);
                let x = index as f64 * slot + gap / 2.0;
                let y = height - bar_height;
                let rect =
                    graphene::Rect::new(x as f32, y as f32, bar_width as f32, bar_height as f32);
                snapshot.append_color(&color, &rect);
            }
            // Reference line at 50% and 100%.
            let top = graphene::Rect::new(0.0, 0.0, width as f32, 1.0);
            snapshot.append_color(&gtk::gdk::RGBA::new(0.5, 0.5, 0.5, 0.35), &top);
        }
    }
}

glib::wrapper! {
    /// Small snapshot-drawn bar chart with values in the 0..100 range.
    pub struct BarChart(ObjectSubclass<imp::BarChart>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl BarChart {
    fn new(red: f32, green: f32, blue: f32) -> Self {
        let chart: Self = glib::Object::new();
        chart.set_hexpand(true);
        chart.set_size_request(280, 80);
        chart.imp().color.set((red, green, blue));
        chart
    }

    fn set_values(&self, values: Vec<f64>) {
        *self.imp().values.borrow_mut() = values;
        self.queue_draw();
    }
}

/// Open the System Monitor window.
pub fn run_window() -> ExitCode {
    let app = adw::Application::builder()
        .application_id("io.github.abhijeet-rai.Ittai.Monitor")
        .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let build = RefCell::new(Some(
        build_window as fn(&adw::Application) -> adw::ApplicationWindow,
    ));
    app.connect_activate(move |app| {
        let manager = ThemeManager::new();
        manager.apply(load_theme_state());
        let builder = build.borrow_mut().take();
        let window = match builder {
            Some(builder) => builder(app),
            None => return,
        };
        manager.attach_window(window.upcast_ref::<gtk::Window>());
        let watch = watch_theme({
            let manager = manager.clone();
            move |state| manager.apply(state)
        });
        if let Some(watch) = watch {
            window.connect_close_request(move |_| {
                let _held = &watch;
                gtk::glib::Propagation::Proceed
            });
        }
        window.present();
    });
    ExitCode::from(app.run_with_args::<&str>(&[]).get())
}

fn page_box() -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    page.set_margin_top(12);
    page.set_margin_bottom(12);
    page.set_margin_start(12);
    page.set_margin_end(12);
    page
}

fn text_label() -> gtk::Label {
    let label = gtk::Label::new(None);
    label.set_xalign(0.0);
    label.set_wrap(true);
    label.set_selectable(true);
    label.set_vexpand(true);
    label
}

fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let notebook = gtk::Notebook::new();
    notebook.set_vexpand(true);
    notebook.set_hexpand(true);

    // CPU page.
    let cpu_page = page_box();
    let cpu_label = text_label();
    let cpu_chart = BarChart::new(0.25, 0.47, 0.86);
    let core_chart = BarChart::new(0.30, 0.68, 0.52);
    core_chart.set_size_request(280, 110);
    let cores_label = text_label();
    cpu_page.append(&cpu_label);
    cpu_page.append(&cpu_chart);
    cpu_page.append(&core_chart);
    cpu_page.append(&cores_label);
    notebook.append_page(&cpu_page, Some(&gtk::Label::new(Some(&tr("CPU")))));

    // Memory page.
    let memory_page = page_box();
    let memory_label = text_label();
    let memory_chart = BarChart::new(0.58, 0.44, 0.86);
    memory_chart.set_size_request(280, 140);
    memory_page.append(&memory_label);
    memory_page.append(&memory_chart);
    notebook.append_page(&memory_page, Some(&gtk::Label::new(Some(&tr("Memory")))));

    // Disks page.
    let disks_page = page_box();
    let disks_label = text_label();
    disks_page.append(&disks_label);
    notebook.append_page(&disks_page, Some(&gtk::Label::new(Some(&tr("Disks")))));

    // Network page.
    let network_page = page_box();
    let network_label = text_label();
    network_page.append(&network_label);
    notebook.append_page(&network_page, Some(&gtk::Label::new(Some(&tr("Network")))));

    // Hardware page.
    let hardware_page = page_box();
    let hardware_label = text_label();
    hardware_page.append(&hardware_label);
    notebook.append_page(
        &hardware_page,
        Some(&gtk::Label::new(Some(&tr("Hardware")))),
    );

    // Processes page.
    let processes_page = page_box();
    let sandbox_notice = capability_notice(
        &tr("Process list is limited inside Flatpak"),
        &tr(
            "The Flatpak sandbox uses a private pid namespace, so /proc shows only a small set of processes. Instead of a misleadingly short list, the process view is hidden here. CPU, memory, disks, network and hardware values are still real.",
        ),
        None::<(&str, fn())>,
    );
    sandbox_notice.set_visible(false);
    processes_page.append(&sandbox_notice);
    let process_controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let filter_entry = gtk::SearchEntry::new();
    filter_entry.set_placeholder_text(Some(&tr("Filter by name, command or pid")));
    filter_entry.set_hexpand(true);
    let sort_drop =
        gtk::DropDown::from_strings(&[&tr("CPU"), &tr("Memory"), &tr("Name"), &tr("PID")]);
    let descending_check = gtk::CheckButton::with_label(&tr("Descending"));
    descending_check.set_active(true);
    let end_button = gtk::Button::with_label(&tr("End process"));
    end_button.add_css_class("destructive-action");
    process_controls.append(&filter_entry);
    process_controls.append(&sort_drop);
    process_controls.append(&descending_check);
    process_controls.append(&end_button);
    processes_page.append(&process_controls);
    let process_factory = gtk::SignalListItemFactory::new();
    process_factory.connect_setup(|_, item| {
        let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let label = gtk::Label::new(None);
        label.set_xalign(0.0);
        label.set_selectable(false);
        label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        list_item.set_child(Some(&label));
    });
    process_factory.connect_bind(|_, item| {
        let Some(list_item) = item.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let Some(string) = list_item
            .item()
            .and_then(|object| object.downcast::<gtk::StringObject>().ok())
        else {
            return;
        };
        let Some(label) = list_item
            .child()
            .and_then(|child| child.downcast::<gtk::Label>().ok())
        else {
            return;
        };
        label.set_text(&string.string());
    });
    let process_list = gtk::ListView::new(
        Some(gtk::SingleSelection::new(Some(gtk::StringList::new(&[])))),
        Some(process_factory),
    );
    process_list.add_css_class("boxed-list");
    let process_scroll = gtk::ScrolledWindow::new();
    process_scroll.set_vexpand(true);
    process_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    process_scroll.set_child(Some(&process_list));
    processes_page.append(&process_scroll);
    let process_status = gtk::Label::new(None);
    process_status.set_xalign(0.0);
    process_status.set_wrap(true);
    process_status.add_css_class("ittai-status");
    processes_page.append(&process_status);
    notebook.append_page(
        &processes_page,
        Some(&gtk::Label::new(Some(&tr("Processes")))),
    );

    // Window and header controls.
    let tool_window = ToolWindow::new(app, &tr("System Monitor"), &notebook);
    let window = tool_window.window().clone();
    tool_window.set_compact(960, 760);
    let interval_spin = gtk::SpinButton::with_range(0.25, 10.0, 0.25);
    interval_spin.set_digits(2);
    interval_spin.set_value(1.0);
    interval_spin.set_tooltip_text(Some(&tr("Refresh interval in seconds")));
    let interval_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    interval_box.append(&gtk::Label::new(Some(&tr("Refresh (s)"))));
    interval_box.append(&interval_spin);
    tool_window.add_header_widget(&interval_box);
    let status = gtk::Label::new(None);
    status.add_css_class("ittai-status");
    tool_window.add_header_widget(&status);

    // State.
    let collector = Rc::new(RefCell::new(Collector::new()));
    let history: Rc<RefCell<Vec<f64>>> = Rc::new(RefCell::new(Vec::new()));
    let displayed: Rc<RefCell<Vec<ProcessInfo>>> = Rc::new(RefCell::new(Vec::new()));
    let all_processes: Rc<RefCell<Vec<ProcessInfo>>> = Rc::new(RefCell::new(Vec::new()));
    let gate = Rc::new(Cell::new((false, false)));
    let paused = Rc::new(Cell::new(false));

    let apply_snapshot = {
        let cpu_label = cpu_label.clone();
        let cpu_chart = cpu_chart.clone();
        let core_chart = core_chart.clone();
        let cores_label = cores_label.clone();
        let memory_label = memory_label.clone();
        let memory_chart = memory_chart.clone();
        let disks_label = disks_label.clone();
        let network_label = network_label.clone();
        let hardware_label = hardware_label.clone();
        let sandbox_notice = sandbox_notice.clone();
        let process_list = process_list.clone();
        let process_status = process_status.clone();
        let displayed = displayed.clone();
        let all_processes = all_processes.clone();
        let history = history.clone();
        let filter_entry = filter_entry.clone();
        let sort_drop = sort_drop.clone();
        let descending_check = descending_check.clone();
        let current_uid = Rc::new(Cell::new(0u32));
        move |snapshot: &SystemSnapshot| {
            current_uid.set(snapshot.current_uid);
            let hours = (snapshot.uptime_secs / 3600.0).floor() as u64;
            let minutes = ((snapshot.uptime_secs % 3600.0) / 60.0).floor() as u64;
            cpu_label.set_text(&format!(
                "{} {:.1}%   {} {:.2} / {:.2} / {:.2}   {} {hours}h {minutes}m",
                tr("Total CPU:"),
                snapshot.cpu.total_percent,
                tr("Load average:"),
                snapshot.loadavg[0],
                snapshot.loadavg[1],
                snapshot.loadavg[2],
                tr("Uptime:"),
            ));
            {
                let mut samples = history.borrow_mut();
                samples.push(snapshot.cpu.total_percent);
                let len = samples.len();
                if len > 120 {
                    samples.drain(0..len - 120);
                }
                cpu_chart.set_values(samples.clone());
            }
            core_chart.set_values(snapshot.cpu.per_core.clone());
            let core_text: Vec<String> = snapshot
                .cpu
                .per_core
                .iter()
                .enumerate()
                .map(|(index, percent)| format!("{} {index}: {percent:.0}%", tr("Core")))
                .collect();
            cores_label.set_text(&core_text.join("   "));

            let memory = &snapshot.memory;
            memory_label.set_text(&format!(
                "{} {} / {} ({:.1}%)\n{} {} / {} ({:.1}%)\n{} {}\n{} {}",
                tr("Memory used:"),
                format_bytes(memory.total_kb.saturating_sub(memory.available_kb) * 1024),
                format_bytes(memory.total_kb * 1024),
                memory.used_percent(),
                tr("Swap used:"),
                format_bytes(memory.swap_total_kb.saturating_sub(memory.swap_free_kb) * 1024),
                format_bytes(memory.swap_total_kb * 1024),
                memory.swap_percent(),
                tr("Available:"),
                format_bytes(memory.available_kb * 1024),
                tr("Cached:"),
                format_bytes(memory.cached_kb * 1024),
            ));
            memory_chart.set_values(vec![memory.used_percent(), memory.swap_percent()]);

            let disks: Vec<String> = snapshot
                .disks
                .iter()
                .map(|disk| {
                    format!(
                        "{} ({}, {})  {} / {} ({:.1}%)  {} {}",
                        disk.mount_point,
                        disk.device,
                        disk.filesystem,
                        format_bytes(disk.used_bytes),
                        format_bytes(disk.total_bytes),
                        disk.used_percent,
                        tr("free:"),
                        format_bytes(disk.available_bytes),
                    )
                })
                .collect();
            disks_label.set_text(&if disks.is_empty() {
                tr("No mounted filesystems could be read")
            } else {
                disks.join("\n")
            });

            let networks: Vec<String> = snapshot
                .networks
                .iter()
                .map(|net| {
                    format!(
                        "{}  {} {}   {} {}   ({} {} / {} {})",
                        net.name,
                        tr("down"),
                        format_rate(net.rx_rate),
                        tr("up"),
                        format_rate(net.tx_rate),
                        tr("total rx"),
                        format_bytes(net.rx_bytes),
                        tr("total tx"),
                        format_bytes(net.tx_bytes),
                    )
                })
                .collect();
            network_label.set_text(&if networks.is_empty() {
                tr("No network interfaces could be read")
            } else {
                networks.join("\n")
            });

            let hardware = &snapshot.hardware;
            let machine = if hardware.product.is_empty() {
                tr("unknown")
            } else {
                hardware.product.clone()
            };
            hardware_label.set_text(&format!(
                "{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}\n{}: {}",
                tr("OS"),
                hardware.os_name,
                tr("Kernel"),
                hardware.kernel,
                tr("Host name"),
                hardware.hostname,
                tr("Machine"),
                machine,
                tr("CPU model"),
                hardware.cpu_model,
                tr("Logical CPUs"),
                hardware.cpu_count,
            ));

            if snapshot.sandboxed {
                sandbox_notice.set_visible(true);
                displayed.borrow_mut().clear();
                process_list.set_model(Some(&gtk::NoSelection::new(Some(gtk::StringList::new(
                    &[],
                )))));
                process_status.set_text(&tr("Process list hidden in the Flatpak sandbox"));
            } else {
                sandbox_notice.set_visible(false);
                let sort = match sort_drop.selected() {
                    1 => ProcessSort::Memory,
                    2 => ProcessSort::Name,
                    3 => ProcessSort::Pid,
                    _ => ProcessSort::Cpu,
                };
                let filtered = filter_processes(&snapshot.processes, &filter_entry.text());
                let mut rows = filtered;
                sort_processes(&mut rows, sort, descending_check.is_active());
                let labels: Vec<String> = rows
                    .iter()
                    .map(|process| {
                        format!(
                            "{:>6}  {:<20}  uid {:<5}  {:>6.1}%  {:>9}  {}",
                            process.pid,
                            process.name,
                            process.uid,
                            process.cpu_percent,
                            format_bytes(process.rss_kb * 1024),
                            process.command,
                        )
                    })
                    .collect();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                let selection = gtk::SingleSelection::new(Some(gtk::StringList::new(&refs)));
                selection.set_autoselect(false);
                selection.set_can_unselect(true);
                process_list.set_model(Some(&selection));
                let count = rows.len();
                *all_processes.borrow_mut() = snapshot.processes.clone();
                *displayed.borrow_mut() = rows;
                let mut text = format!("{}: {count}", tr("Processes"));
                if !snapshot.warnings.is_empty() {
                    text.push_str(&format!("   ({})", snapshot.warnings.join("; ")));
                }
                process_status.set_text(&text);
            }
        }
    };

    let selected_process = {
        let process_list = process_list.clone();
        let displayed = displayed.clone();
        move || -> Option<ProcessInfo> {
            let selection = process_list
                .model()
                .and_then(|model| model.downcast::<gtk::SingleSelection>().ok())?;
            let index = selection.selected() as usize;
            displayed.borrow().get(index).cloned()
        }
    };

    // End process with confirmation and ownership re-check.
    {
        let selected_process = selected_process.clone();
        let window_for = window.clone();
        let status = status.clone();
        let filter_entry = filter_entry.clone();
        end_button.connect_clicked(move |_| {
            let Some(process) = selected_process() else {
                status.set_text(&tr("Select a process first"));
                return;
            };
            if let Err(error) = can_end_process(
                process.pid,
                process.uid,
                ittai_monitor_logic::collect::current_uid(),
                std::process::id(),
            ) {
                status.set_text(&error);
                return;
            }
            let dialog = adw::AlertDialog::new(
                Some(&tr("End this process?")),
                Some(&format!(
                    "{}: {} ({})\n{}",
                    tr("Process"),
                    process.name,
                    process.pid,
                    tr("Only processes owned by your user can be ended. No root is used."),
                )),
            );
            dialog.add_response("cancel", &tr("Cancel"));
            dialog.add_response("end", &tr("End process"));
            dialog.set_response_appearance("end", adw::ResponseAppearance::Destructive);
            dialog.set_default_response(Some("cancel"));
            dialog.set_close_response("cancel");
            let status = status.clone();
            let filter_entry = filter_entry.clone();
            let pid = process.pid;
            dialog.connect_response(None, move |_, response| {
                if response == "end" {
                    match end_process(pid, EndSignal::Term) {
                        Ok(()) => {
                            let text = format!("{} {pid}", tr("End request sent to process"));
                            status.set_text(&text);
                        }
                        Err(error) => status.set_text(&error),
                    }
                }
                let _ = &filter_entry;
            });
            let parent: gtk::Window = window_for.clone().upcast();
            dialog.choose(Some(&parent), None::<&gtk::gio::Cancellable>, |_| {});
        });
    }

    // Controls trigger an immediate resort using the last snapshot's process
    // rows; the next tick refreshes from /proc.
    {
        let process_list = process_list.clone();
        let displayed = displayed.clone();
        let all_processes_sync = all_processes.clone();
        let filter_sync = filter_entry.clone();
        let sort_sync = sort_drop.clone();
        let descending_sync = descending_check.clone();
        let sync = move || {
            let sort = match sort_sync.selected() {
                1 => ProcessSort::Memory,
                3 => ProcessSort::Pid,
                2 => ProcessSort::Name,
                _ => ProcessSort::Cpu,
            };
            let mut rows = filter_processes(&all_processes_sync.borrow(), &filter_sync.text());
            sort_processes(&mut rows, sort, descending_sync.is_active());
            let labels: Vec<String> = rows
                .iter()
                .map(|process| {
                    format!(
                        "{:>6}  {:<20}  uid {:<5}  {:>6.1}%  {:>9}  {}",
                        process.pid,
                        process.name,
                        process.uid,
                        process.cpu_percent,
                        format_bytes(process.rss_kb * 1024),
                        process.command,
                    )
                })
                .collect();
            let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
            let selection = gtk::SingleSelection::new(Some(gtk::StringList::new(&refs)));
            selection.set_autoselect(false);
            selection.set_can_unselect(true);
            process_list.set_model(Some(&selection));
            *displayed.borrow_mut() = rows;
        };
        let sync: Rc<dyn Fn()> = Rc::new(sync);
        {
            let sync = sync.clone();
            filter_entry.connect_search_changed(move |_| sync());
        }
        {
            let sync = sync.clone();
            sort_drop.connect_selected_notify(move |_| sync());
        }
        {
            let sync = sync.clone();
            descending_check.connect_toggled(move |_| sync());
        }
    }

    // Gate updates.
    {
        let gate = gate.clone();
        let window_gate = window.clone();
        let update = move || {
            let snapshot = (window_gate.is_visible(), window_gate.is_active());
            gate.set(snapshot);
        };
        update();
        let update_visible = update.clone();
        window.connect_notify_local(Some("visible"), move |_, _| update_visible());
        let update_active = update.clone();
        window.connect_is_active_notify(move |_| update_active());
    }

    // Refresh loop: runs every 100 ms but collects only when the window is
    // visible and focused and the configured interval has passed.
    {
        let gate = gate.clone();
        let paused = paused.clone();
        let collector = collector.clone();
        let interval_spin = interval_spin.clone();
        let status = status.clone();
        let apply_snapshot = apply_snapshot;
        let last = Rc::new(RefCell::new(Instant::now() - Duration::from_secs(30)));
        gtk::glib::timeout_add_local(Duration::from_millis(100), move || {
            let (visible, focused) = gate.get();
            if !(visible && focused) {
                if !paused.get() {
                    paused.set(true);
                    status.set_text(&tr(
                        "Paused: refresh runs only while the window is visible and focused",
                    ));
                }
                return gtk::glib::ControlFlow::Continue;
            }
            if paused.get() {
                paused.set(false);
                status.set_text(&tr("Refreshing"));
            }
            let interval = interval_spin.value().max(0.25);
            let due = last.borrow().elapsed().as_secs_f64() >= interval;
            if !due {
                return gtk::glib::ControlFlow::Continue;
            }
            *last.borrow_mut() = Instant::now();
            let result = collector.borrow_mut().sample(true);
            match result {
                Ok(snapshot) => {
                    apply_snapshot(&snapshot);
                }
                Err(error) => {
                    status.set_text(&format!("{}: {error}", tr("Cannot read system data")))
                }
            }
            gtk::glib::ControlFlow::Continue
        });
    }

    window
}
