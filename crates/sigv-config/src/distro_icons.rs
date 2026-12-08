//! Canonical monochrome distro marks for the `sigv-bar` start trigger.
//!
//! `bar.distro_mark` stores a stable [`DistroIcon::id`]. Aliases keep older hand-edited
//! `bar.toml` files and mockup ids (`eos`, `nix`, `tux`, …) working. Unknown or empty
//! values resolve to [`DEFAULT_MARK`] so the launcher never renders a blank trigger.
//!
//! The SVGs are embedded with `include_str!` and must be monochrome (`#ffffff` fill or
//! stroke): `sigv-render` rasterizes the alpha mask once and tints it per polarity.

/// Mark used when `bar.distro_mark` is empty or unknown.
pub const DEFAULT_MARK: &str = "arch";

/// One selectable launcher mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DistroIcon {
    /// Stable value persisted in `bar.toml`.
    pub id: &'static str,
    /// Human-readable label shown in Settings.
    pub name: &'static str,
    /// Legacy or mockup ids that resolve to this mark.
    pub aliases: &'static [&'static str],
    /// Monochrome SVG (`#ffffff` fill/stroke) tinted by the renderer.
    pub svg: &'static str,
}

/// Ordered picker catalog. `sigv` is intentionally last: it is the product mark, not a distro.
pub const DISTRO_ICONS: &[DistroIcon] = &[
    DistroIcon {
        id: "arch",
        name: "Arch Linux",
        aliases: &["archlinux", "arch linux"],
        svg: include_str!("../assets/distros/archlinux.svg"),
    },
    DistroIcon {
        id: "endeavouros",
        name: "EndeavourOS",
        aliases: &["endeavour", "endeavour os", "eos"],
        svg: include_str!("../assets/distros/endeavouros.svg"),
    },
    DistroIcon {
        id: "nixos",
        name: "NixOS",
        aliases: &["nix"],
        svg: include_str!("../assets/distros/nixos.svg"),
    },
    DistroIcon {
        id: "fedora",
        name: "Fedora",
        aliases: &[],
        svg: include_str!("../assets/distros/fedora.svg"),
    },
    DistroIcon {
        id: "debian",
        name: "Debian",
        aliases: &["deb"],
        svg: include_str!("../assets/distros/debian.svg"),
    },
    DistroIcon {
        id: "ubuntu",
        name: "Ubuntu",
        aliases: &[],
        svg: include_str!("../assets/distros/ubuntu.svg"),
    },
    DistroIcon {
        id: "cachyos",
        name: "CachyOS",
        aliases: &["cachy"],
        svg: include_str!("../assets/distros/cachyos.svg"),
    },
    DistroIcon {
        id: "gentoo",
        name: "Gentoo",
        aliases: &[],
        svg: include_str!("../assets/distros/gentoo.svg"),
    },
    DistroIcon {
        id: "opensuse",
        name: "openSUSE",
        aliases: &["suse", "open suse"],
        svg: include_str!("../assets/distros/opensuse.svg"),
    },
    DistroIcon {
        id: "linux",
        name: "Linux Tux",
        aliases: &["tux", "generic"],
        svg: include_str!("../assets/distros/linux.svg"),
    },
    DistroIcon {
        id: "sigv",
        name: "SIGV Vector",
        aliases: &["sigv-vector"],
        svg: include_str!("../assets/distros/sigv.svg"),
    },
];

/// Resolve a stored `bar.distro_mark` value, case-insensitively and with aliases.
pub fn find(raw: &str) -> Option<&'static DistroIcon> {
    let key = raw.trim().to_ascii_lowercase();
    if key.is_empty() {
        return None;
    }
    DISTRO_ICONS
        .iter()
        .find(|icon| icon.id == key.as_str() || icon.aliases.contains(&key.as_str()))
}

/// Resolve a stored value, falling back to [`DEFAULT_MARK`] for unknown or empty values.
pub fn resolve(raw: &str) -> &'static DistroIcon {
    find(raw).unwrap_or_else(|| {
        find(DEFAULT_MARK).expect("distro icon catalog must contain DEFAULT_MARK")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_ids_and_aliases_are_unique() {
        let mut seen = std::collections::BTreeSet::new();
        for icon in DISTRO_ICONS {
            assert!(!icon.id.is_empty());
            assert!(!icon.name.is_empty());
            assert!(seen.insert(icon.id), "duplicate icon id: {}", icon.id);
            for alias in icon.aliases {
                assert!(!alias.is_empty());
                assert!(
                    seen.insert(alias),
                    "alias '{alias}' duplicates an id or another alias"
                );
            }
            assert!(
                icon.svg.contains("#ffffff"),
                "{} must be a white monochrome SVG",
                icon.id
            );
            assert!(
                icon.svg.contains("viewBox="),
                "{} must declare a viewBox",
                icon.id
            );
        }
        assert!(seen.contains(DEFAULT_MARK));
    }

    #[test]
    fn aliases_resolve_to_canonical_ids() {
        assert_eq!(find("  EOS ").map(|i| i.id), Some("endeavouros"));
        assert_eq!(find("endeavour").map(|i| i.id), Some("endeavouros"));
        assert_eq!(find("nix").map(|i| i.id), Some("nixos"));
        assert_eq!(find("archlinux").map(|i| i.id), Some("arch"));
        assert_eq!(find("TUX").map(|i| i.id), Some("linux"));
        assert_eq!(find("sigv").map(|i| i.id), Some("sigv"));
    }

    #[test]
    fn unknown_and_empty_values_fall_back_to_default() {
        assert_eq!(find("").map(|i| i.id), None);
        assert_eq!(find("   ").map(|i| i.id), None);
        assert_eq!(resolve("not-a-distro").id, DEFAULT_MARK);
        assert_eq!(resolve("").id, DEFAULT_MARK);
    }
}
