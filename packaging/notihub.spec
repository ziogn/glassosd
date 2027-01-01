# SPDX-FileCopyrightText: 2026 notiHub contributors
# SPDX-License-Identifier: GPL-2.0-or-later

Name:           notihub
Version:        1.0.0
Release:        1%{?dist}
Summary:        Notification daemon, OSD and notification centre for Wayland

License:        GPL-2.0-or-later AND CC0-1.0
URL:            https://github.com/ziogn/notiHub
Source0:        %{name}-%{version}.tar.gz

BuildRequires:  cargo
BuildRequires:  rust >= 1.88
BuildRequires:  systemd-rpm-macros
BuildRequires:  dbus-daemon
BuildRequires:  gzip

Conflicts:      glassosd
Obsoletes:      glassosd
Recommends:     notihub-notify-config
Recommends:     xdg-desktop-portal
Recommends:     wireplumber
Recommends:     brightnessctl
Recommends:     NetworkManager
Suggests:       playerctl
Suggests:       libnotify
Suggests:       libcanberra
Suggests:       systemd
Suggests:       power-profiles-daemon
Suggests:       rfkill

%description
notiHub is a unified notification daemon, on-screen display, notification
centre and control panel for Wayland compositors implementing
wlr-layer-shell. It implements org.freedesktop.Notifications with the KDE
extensions, the XDG desktop portal notification backend and the
org.notihub.Daemon control interface, with persistent history,
do-not-disturb, per-app rules and theming.

%package -n notihub-notify-config
Summary:        System-wide notification preset for notiHub
BuildArch:      noarch
License:        GPL-2.0-or-later
Requires:       notihub >= %{version}-%{release}
Obsoletes:      glassosd-notify-config
Conflicts:      glassosd-notify-config
Recommends:     notihub

%description -n notihub-notify-config
Ships /etc/xdg/notihubrc containing the 20 default notification and placement
keys. Language and DoNotDisturb are deliberately not set. A user's
~/.config/notihubrc takes precedence. Contains no themes.

%prep
%autosetup -n %{name}-%{version}

%build
cargo build --release --locked -p notihub-daemon -p notihub-cli

%check
cargo test --release --locked -p notihub-core

%install
NOTIHUB_BIN_DIR="$PWD/target/release" packaging/stage.sh %{_prefix} %{buildroot} %{version}
install -Dm644 packaging/notihub/notihubrc %{buildroot}%{_sysconfdir}/xdg/notihubrc

%files
%license LICENSE
%license LICENSES/GPL-2.0-or-later.txt
%license LICENSES/CC0-1.0.txt
%{_datadir}/doc/notihub/
%{_bindir}/notihub
%{_bindir}/notihubctl
%{_bindir}/notihub-setup
%{_userunitdir}/notihub.service
%{_datadir}/dbus-1/services/org.freedesktop.Notifications.service
%{_datadir}/dbus-1/services/org.freedesktop.impl.portal.desktop.notihub.service
%{_datadir}/xdg-desktop-portal/portals/notihub.portal
%{_mandir}/man1/notihub.1*
%{_mandir}/man1/notihubctl.1*
%{_mandir}/man5/notihubrc.5*
%{_datadir}/notihub/themes/
%{_datadir}/notihub/locale/
%{_datadir}/notihub/demo-notifications.sh

%files -n notihub-notify-config
%config(noreplace) %{_sysconfdir}/xdg/notihubrc

%changelog
* Thu Jan 01 2026 notiHub contributors <notihub@users.noreply.github.com> - 1.0.0-1
- Initial notiHub 1.0.0 release: Rust rewrite, renamed from glassosd.
