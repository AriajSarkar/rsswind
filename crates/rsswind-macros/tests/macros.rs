use rsswind_macros::{css_classes, tw};

#[test]
fn tw_macro_returns_validated_static_str() {
    const BASE: &str = tw!("flex items-center gap-3 p-4 hover:bg-blue-500/80");
    const ARBITRARY: &str = tw!("w-[calc(100%-1rem)] bg-[#112233] -translate-x-1/2 !mt-0");
    const VARIANTS: &str = tw!(
        "dark:md:@sm:group-hover:data-[state=open]:starting:before:opacity-100 aria-selected:bg-zinc-800"
    );
    const RAW: &str = tw!(r#"bg-[url("a.png")] content-['ok']"#);

    assert_eq!(BASE, "flex items-center gap-3 p-4 hover:bg-blue-500/80");
    assert_eq!(ARBITRARY, "w-[calc(100%-1rem)] bg-[#112233] -translate-x-1/2 !mt-0");
    assert_eq!(
        VARIANTS,
        "dark:md:@sm:group-hover:data-[state=open]:starting:before:opacity-100 aria-selected:bg-zinc-800"
    );
    assert_eq!(RAW, r#"bg-[url("a.png")] content-['ok']"#);
}

#[test]
fn css_classes_macro_joins_and_normalizes_whitespace() {
    const JOINED: &str = css_classes!(
        "  flex   items-center ",
        "gap-2",
        "",
        "hover:text-white focus-visible:ring-2",
    );
    assert_eq!(JOINED, "flex items-center gap-2 hover:text-white focus-visible:ring-2");
}
