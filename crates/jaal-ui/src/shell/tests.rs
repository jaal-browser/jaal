use super::*;

#[test]
fn a_native_anchor_follows_the_sidebar_side_and_expanded_view() {
    let anchor = |right, viewport, x| {
        bounds_to_rect(
            Bounds::new(gpui::point(px(x), px(42.)), gpui::size(px(20.), px(20.))),
            sidebar_origin_x(right, 1000, px(viewport)),
        )
    };
    assert_eq!(anchor(false, 236., 204.).x, 204);
    assert_eq!(anchor(true, 236., 204.).x, 968);
    // The same address button shifts inside the expanded child view.
    assert_eq!(anchor(true, 312., 280.).x, 968);
    assert_eq!(anchor(true, 312., 60.).x, 748);
}

#[test]
fn a_url_splits_into_the_host_and_the_rest() {
    assert_eq!(
        split_url("https://www.example.com/a/b?c=d"),
        ("example.com".into(), "/a/b?c=d".into())
    );
    assert_eq!(
        split_url("https://example.com/"),
        ("example.com".into(), String::new())
    );
    assert_eq!(
        split_url("https://example.com"),
        ("example.com".into(), String::new())
    );
    assert_eq!(
        split_url("file:///C:/src/jaal/engine/test/m2-page.html"),
        ("file".into(), "/m2-page.html".into())
    );
    assert_eq!(split_url(""), (String::new(), String::new()));
}

#[test]
fn a_tab_is_labelled_by_its_title_or_else_its_address() {
    assert_eq!(
        tab_label("Example Domain", "https://example.com/"),
        "Example Domain"
    );
    assert_eq!(
        tab_label("", "https://example.com/docs"),
        "example.com/docs"
    );
    assert_eq!(tab_label("  ", ""), "New tab");
}

#[test]
fn engine_pixels_become_an_image_and_a_wrong_size_is_refused() {
    let image = render_image(jaal_engine::Image {
        width: 2,
        height: 1,
        bgra: vec![0, 0, 255, 255, 255, 0, 0, 128],
    })
    .expect("a 2 by 1 image with 8 bytes");
    assert_eq!(
        image.size(0),
        gpui::size(gpui::DevicePixels(2), gpui::DevicePixels(1))
    );
    // GPUI draws these bytes as they are: BGRA, straight alpha.
    assert_eq!(
        image.as_bytes(0),
        Some(&[0, 0, 255, 255, 255, 0, 0, 128][..])
    );

    assert!(
        render_image(jaal_engine::Image {
            width: 2,
            height: 2,
            bgra: vec![0; 8],
        })
        .is_none()
    );
}

#[test]
fn only_a_tab_that_showed_a_page_leaves_a_close_in_the_journal() {
    assert!(!super::records_tab_close(false, true, None));
    assert!(super::records_tab_close(false, false, None));
    assert!(!super::records_tab_close(true, false, None));
    assert!(!super::records_tab_close(
        false,
        false,
        Some(super::TabClose::Unload)
    ));
}
use super::*;

#[test]
fn a_native_anchor_follows_the_sidebar_side_and_expanded_view() {
    let anchor = |right, viewport, x| {
        bounds_to_rect(
            Bounds::new(gpui::point(px(x), px(42.)), gpui::size(px(20.), px(20.))),
            sidebar_origin_x(right, 1000, px(viewport)),
        )
    };
    assert_eq!(anchor(false, 236., 204.).x, 204);
    assert_eq!(anchor(true, 236., 204.).x, 968);
    // The same address button shifts inside the expanded child view.
    assert_eq!(anchor(true, 312., 280.).x, 968);
    assert_eq!(anchor(true, 312., 60.).x, 748);
}

#[test]
fn a_url_splits_into_the_host_and_the_rest() {
    assert_eq!(
        split_url("https://www.example.com/a/b?c=d"),
        ("example.com".into(), "/a/b?c=d".into())
    );
    assert_eq!(
        split_url("https://example.com/"),
        ("example.com".into(), String::new())
    );
    assert_eq!(
        split_url("https://example.com"),
        ("example.com".into(), String::new())
    );
    assert_eq!(
        split_url("file:///C:/src/jaal/engine/test/m2-page.html"),
        ("file".into(), "/m2-page.html".into())
    );
    assert_eq!(split_url(""), (String::new(), String::new()));
}

#[test]
fn a_tab_is_labelled_by_its_title_or_else_its_address() {
    assert_eq!(
        tab_label("Example Domain", "https://example.com/"),
        "Example Domain"
    );
    assert_eq!(
        tab_label("", "https://example.com/docs"),
        "example.com/docs"
    );
    assert_eq!(tab_label("  ", ""), "New tab");
}

#[test]
fn engine_pixels_become_an_image_and_a_wrong_size_is_refused() {
    let image = render_image(jaal_engine::Image {
        width: 2,
        height: 1,
        bgra: vec![0, 0, 255, 255, 255, 0, 0, 128],
    })
    .expect("a 2 by 1 image with 8 bytes");
    assert_eq!(
        image.size(0),
        gpui::size(gpui::DevicePixels(2), gpui::DevicePixels(1))
    );
    // GPUI draws these bytes as they are: BGRA, straight alpha.
    assert_eq!(
        image.as_bytes(0),
        Some(&[0, 0, 255, 255, 255, 0, 0, 128][..])
    );

    assert!(
        render_image(jaal_engine::Image {
            width: 2,
            height: 2,
            bgra: vec![0; 8],
        })
        .is_none()
    );
}
