use std::{future::Future, pin::Pin};

use crate::{
    MountedData, MountedError, MountedResult, WindowMetrics,
    geometry::{
        PixelsVector2D,
        euclid::{Point2D, Size2D},
    },
};
use wasm_bindgen::JsCast;

use super::{Synthetic, WebEventExt};

impl crate::RenderedElementBacking for Synthetic<web_sys::Element> {
    fn get_scroll_offset(
        &self,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = crate::MountedResult<crate::geometry::PixelsVector2D>>,
        >,
    > {
        let left = self.event.scroll_left();
        let top = self.event.scroll_top();
        let result = Ok(crate::geometry::PixelsVector2D::new(
            left as f64,
            top as f64,
        ));
        Box::pin(async { result })
    }

    fn get_scroll_size(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = crate::MountedResult<crate::geometry::PixelsSize>>>,
    > {
        let width = self.event.scroll_width();
        let height = self.event.scroll_height();
        let result = Ok(crate::geometry::PixelsSize::new(
            width as f64,
            height as f64,
        ));
        Box::pin(async { result })
    }

    fn get_client_rect(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = crate::MountedResult<crate::geometry::PixelsRect>>>,
    > {
        let rect = self.event.get_bounding_client_rect();
        let result = Ok(crate::geometry::PixelsRect::new(
            Point2D::new(rect.left(), rect.top()),
            Size2D::new(rect.width(), rect.height()),
        ));
        Box::pin(async { result })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        &self.event
    }

    fn scroll_to(
        &self,
        input_options: crate::ScrollToOptions,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::MountedResult<()>>>> {
        let options = web_sys::ScrollIntoViewOptions::new();
        options.set_behavior(match input_options.behavior {
            crate::ScrollBehavior::Instant => web_sys::ScrollBehavior::Instant,
            crate::ScrollBehavior::Smooth => web_sys::ScrollBehavior::Smooth,
        });
        options.set_block(match input_options.vertical {
            crate::ScrollLogicalPosition::Start => web_sys::ScrollLogicalPosition::Start,
            crate::ScrollLogicalPosition::Center => web_sys::ScrollLogicalPosition::Center,
            crate::ScrollLogicalPosition::End => web_sys::ScrollLogicalPosition::End,
            crate::ScrollLogicalPosition::Nearest => web_sys::ScrollLogicalPosition::Nearest,
        });
        options.set_inline(match input_options.horizontal {
            crate::ScrollLogicalPosition::Start => web_sys::ScrollLogicalPosition::Start,
            crate::ScrollLogicalPosition::Center => web_sys::ScrollLogicalPosition::Center,
            crate::ScrollLogicalPosition::End => web_sys::ScrollLogicalPosition::End,
            crate::ScrollLogicalPosition::Nearest => web_sys::ScrollLogicalPosition::Nearest,
        });
        self.event
            .scroll_into_view_with_scroll_into_view_options(&options);

        Box::pin(async { Ok(()) })
    }

    fn scroll(
        &self,
        coordinates: crate::geometry::PixelsVector2D,
        behavior: crate::ScrollBehavior,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::MountedResult<()>>>> {
        let options = web_sys::ScrollToOptions::new();
        options.set_top(coordinates.y);
        options.set_left(coordinates.x);
        match behavior {
            crate::ScrollBehavior::Instant => {
                options.set_behavior(web_sys::ScrollBehavior::Instant);
            }
            crate::ScrollBehavior::Smooth => {
                options.set_behavior(web_sys::ScrollBehavior::Smooth);
            }
        }
        self.event.scroll_with_scroll_to_options(&options);

        Box::pin(async { Ok(()) })
    }

    fn set_focus(
        &self,
        focus: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = crate::MountedResult<()>>>> {
        #[derive(Debug)]
        struct FocusError(wasm_bindgen::JsValue);

        impl std::fmt::Display for FocusError {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                write!(f, "failed to focus element {:?}", self.0)
            }
        }

        impl std::error::Error for FocusError {}

        let result = self
            .event
            .dyn_ref::<web_sys::HtmlElement>()
            .ok_or_else(|| {
                crate::MountedError::OperationFailed(Box::new(FocusError(
                    self.event.clone().into(),
                )))
            })
            .and_then(|e| {
                (if focus { e.focus() } else { e.blur() })
                    .map_err(|err| crate::MountedError::OperationFailed(Box::new(FocusError(err))))
            });
        Box::pin(async { result })
    }

    fn set_pointer_capture(
        &self,
        pointer_id: i32,
    ) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        let result = self
            .event
            .set_pointer_capture(pointer_id)
            .map_err(|err| MountedError::OperationFailed(format!("{err:?}").into()));
        Box::pin(async { result })
    }

    fn release_pointer_capture(
        &self,
        pointer_id: i32,
    ) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        let result = self
            .event
            .release_pointer_capture(pointer_id)
            .map_err(|err| MountedError::OperationFailed(format!("{err:?}").into()));
        Box::pin(async { result })
    }

    fn show_modal(&self) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        let result = self
            .event
            .dyn_ref::<web_sys::HtmlDialogElement>()
            .ok_or(MountedError::NotSupported)
            .and_then(|dialog| dialog.show_modal().map_err(js_failure));
        Box::pin(async { result })
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        let result = self
            .event
            .dyn_ref::<web_sys::HtmlDialogElement>()
            .ok_or(MountedError::NotSupported)
            .map(|dialog| dialog.close());
        Box::pin(async { result })
    }

    fn click(&self) -> Pin<Box<dyn Future<Output = MountedResult<()>>>> {
        let result = self
            .event
            .dyn_ref::<web_sys::HtmlElement>()
            .ok_or(MountedError::NotSupported)
            .map(|element| element.click());
        Box::pin(async { result })
    }

    fn is_image_complete(&self) -> Pin<Box<dyn Future<Output = MountedResult<bool>>>> {
        let result = self
            .event
            .dyn_ref::<web_sys::HtmlImageElement>()
            .ok_or(MountedError::NotSupported)
            .map(|image| image.complete());
        Box::pin(async { result })
    }

    fn window_metrics(&self) -> Pin<Box<dyn Future<Output = MountedResult<WindowMetrics>>>> {
        let result = web_sys::window()
            .ok_or(MountedError::NotSupported)
            .and_then(|window| {
                let number = |value: Result<wasm_bindgen::JsValue, wasm_bindgen::JsValue>| {
                    value
                        .map(|value| value.as_f64().unwrap_or(0.0))
                        .map_err(js_failure)
                };
                let inner_size = Size2D::new(
                    number(window.inner_width())?,
                    number(window.inner_height())?,
                );
                let scroll = PixelsVector2D::new(
                    window.scroll_x().map_err(js_failure)?,
                    window.scroll_y().map_err(js_failure)?,
                );
                let mut metrics =
                    WindowMetrics::new(inner_size, window.device_pixel_ratio(), scroll);
                if let Some(viewport) = window.visual_viewport() {
                    metrics.visual_viewport_offset =
                        PixelsVector2D::new(viewport.offset_left(), viewport.offset_top());
                    metrics.visual_viewport_size = Size2D::new(viewport.width(), viewport.height());
                }
                Ok(metrics)
            });
        Box::pin(async { result })
    }
}

fn js_failure(err: wasm_bindgen::JsValue) -> MountedError {
    MountedError::OperationFailed(format!("{err:?}").into())
}

impl WebEventExt for MountedData {
    type WebEvent = web_sys::Element;

    #[inline(always)]
    fn try_as_web_event(&self) -> Option<web_sys::Element> {
        self.downcast::<web_sys::Element>().cloned()
    }
}
