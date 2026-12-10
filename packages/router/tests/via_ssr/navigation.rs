use dioxus::prelude::*;
use dioxus_vdom::NoOpMutations;
use std::sync::atomic::AtomicUsize;

// Regression test for <https://github.com/DioxusLabs/dioxus/issues/3235>
#[test]
fn layout_retains_state_after_navigation() {
    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();

    vdom.render_immediate(&mut NoOpMutations);
    let as_string = dioxus_ssr::render(&vdom);
    assert_eq!(as_string, "Other");
}

fn app() -> Element {
    rsx! {
        Router::<Route> {}
    }
}

// Turn off rustfmt since we're doing layouts and routes in the same enum
#[derive(Routable, Clone, Debug, PartialEq)]
#[rustfmt::skip]
enum Route {
    // Wrap Home in a Navbar Layout
    #[layout(NavBar)]
        // The default route is always "/" unless otherwise specified
        #[route("/")]
        Home {},
            
        #[route("/other")]
        Other {},
}

#[component]
fn NavBar() -> Element {
    static NAVBARS_CREATED: AtomicUsize = AtomicUsize::new(0);
    use_hook(|| {
        let navbars_created = NAVBARS_CREATED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        println!("creating navbar #{navbars_created}");
        if navbars_created > 0 {
            panic!(
                "layouts should not be recreated when switching between two routes under the nav bar"
            );
        }
    });

    // Queue an effect to navigate to the other route after rebuild_in_place
    use_effect(|| {
        router().push(Route::Other {});
    });

    rsx! {
        Outlet::<Route> {}
    }
}

#[component]
fn Home() -> Element {
    rsx! {
        "Home!"
    }
}

#[component]
fn Other() -> Element {
    rsx! {
        "Other"
    }
}

#[test]
fn external_navigation_refuses_script_urls() {
    use dioxus_history::{History, MemoryHistory};
    use dioxus_router::components::HistoryProvider;
    use std::{cell::RefCell, rc::Rc};

    thread_local! {
        static OPENED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        static FAILED: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    }

    /// Reports every external URL as opened, so only the router can refuse one.
    #[derive(Default)]
    struct OpensEverything(MemoryHistory);

    impl History for OpensEverything {
        fn current_route(&self) -> String {
            self.0.current_route()
        }
        fn go_back(&self) {
            self.0.go_back()
        }
        fn go_forward(&self) {
            self.0.go_forward()
        }
        fn push(&self, route: String) {
            self.0.push(route)
        }
        fn replace(&self, path: String) {
            self.0.replace(path)
        }
        fn external(&self, url: String) -> bool {
            OPENED.with_borrow_mut(|opened| opened.push(url));
            true
        }
    }

    #[derive(Routable, Clone, Debug, PartialEq)]
    enum Route {
        #[route("/")]
        Root {},
    }

    #[component]
    fn Root() -> Element {
        use_hook(|| {
            let failed = [" java\tscript:alert(1)", "https://dioxuslabs.com/"]
                .map(|url| router().push(url).is_some());
            FAILED.with_borrow_mut(|f| f.extend(failed));
        });
        rsx! {}
    }

    fn app() -> Element {
        rsx! {
            HistoryProvider {
                history: |_| Rc::new(OpensEverything::default()) as Rc<dyn History>,
                Router::<Route> {}
            }
        }
    }

    let mut vdom = VirtualDom::new(app);
    vdom.rebuild_in_place();

    assert_eq!(FAILED.take(), [true, false]);
    assert_eq!(OPENED.take(), ["https://dioxuslabs.com/"]);
}
