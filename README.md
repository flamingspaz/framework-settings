# Framework Settings

Framework laptop settings, in KDE System Settings or as a standalone app:
battery charge limits, fans and temperatures, fingerprint LED and haptic
touchpad settings, and firmware and USB-C port information.

| Battery                          | Thermals                           |
| -------------------------------- | ---------------------------------- |
| ![Battery tab](docs/battery.png) | ![Thermals tab](docs/thermals.png) |
| **Input**                        | **System**                         |
| ![Input tab](docs/touchpad.png)  | ![System tab](docs/system.png)     |

## Features

- **Overview:** a read-only summary of battery, temperatures, fans,
  throttling and firmware, with hardware controls kept on their dedicated tabs.
- **Battery:** set a charge limit, charge to 100% once with _Override Charge
  Limit_ (the limit comes back after the next restart), and slow down
  charging to reduce heat and battery wear.
- **Schedule:** change the charge limit, the charging speed or both at set
  times on selected weekdays, for example to charge slowly overnight. The
  service runs the schedule, so enable it to start at boot.
- **Thermals:** live temperatures, fan speed and throttling status.
  Leave the fans on automatic, or fix their speed.
- **Input:** fingerprint reader LED brightness, a keyboard backlight timeout,
  and haptic touchpad feedback strength and click force.
- **System:** model, BIOS, EC and PD controller firmware versions, camera and
  microphone privacy switches, and what's connected to each USB-C port.

It's built on Framework's own
[`framework_lib`](https://github.com/FrameworkComputer/framework-system).

## Supported hardware

Developed and tested on the **Framework Laptop 13 Pro (Intel Core Ultra
Series 3)**. Other Framework laptops use the same embedded controller
interface, so most features should work there too, but they haven't been
tested.

The System Settings module requires KDE Plasma 6. The standalone
`framework-settings` app only needs Qt plus KDE Frameworks Kirigami and KI18n,
so it works on other desktops too.

## Install

Packages for each distribution are on the
[latest release](https://github.com/flamingspaz/framework-settings/releases/latest).
See [docs/INSTALL.md](docs/INSTALL.md) for which packages to pick, and for
your distribution:

- [Arch Linux](docs/INSTALL.md#arch-linux)
- [Ubuntu 26.04](docs/INSTALL.md#ubuntu-2604)
- [Fedora](docs/INSTALL.md#fedora)
- [NixOS (nixpkgs)](docs/INSTALL.md#nixos-nixpkgs),
  [Flakes](docs/INSTALL.md#nixos-flakes) or
  [nix-channel](docs/INSTALL.md#nixos-nix-channel)
- [Other distributions (tarball)](docs/INSTALL.md#tarball-other-distributions)

Then open **System Settings → System → Framework Laptop**, or launch
**Framework Settings** on other desktops.

The `frameworkd` service starts on its own when you open the settings
page. Enabling it also starts it at boot, so settings the hardware forgets
(charge limit, charge speed, touchpad feedback, click force) are applied again
after a restart. The service also re-applies them when the laptop wakes up.

To uninstall, see [Uninstalling](docs/INSTALL.md#uninstalling).

## Permissions

Changing hardware settings needs root, so a small system service does it on
the settings page's behalf. Whether you're asked for a password:

| Setting                                                  | Password?                              |
| -------------------------------------------------------- | -------------------------------------- |
| Battery charging and charge schedule                     | No                                     |
| Touchpad, fingerprint LED and keyboard backlight timeout | No                                     |
| Fan control                                              | Yes, then remembered for a few minutes |

Fan control asks because a fixed fan speed can let the laptop run hot. The
embedded controller still shuts the laptop down before it overheats, and the
fans go back to automatic when the service stops or the laptop restarts.

When you're logged in remotely (over SSH, for example), every change asks
for an administrator password.

## Things to know

- **The charge limit slider is temporary.** Plasma's Power Management page
  doesn't expose the Framework 13 Pro charge limit correctly yet, so this
  module provides one for now. Once Plasma does, the slider will be removed
  from here. Until then, both write the same EC setting, so set the limit in
  only one place.
- Haptic and click force settings only apply to the haptic touchpads found
  on the 13 Pro Input Cover.
- Keyboard backlight brightness is left to Plasma and Fn+Space; this module
  only adds a timeout. See
  [how the timeout works](docs/architecture.md#keyboard-backlight-timeout).
- USB-C port names follow `framework_tool --pdports`.

## Languages

The KCM and standalone `framework-settings` app both include English. Dutch,
German, Spanish and French need the optional `framework-settings-translations`
package; without it, both show English whatever your desktop language is.
With it installed, they follow your desktop language.

The non-English translations were machine-generated and haven't been reviewed
by native speakers yet, so corrections are welcome. See
[docs/translations.md](docs/translations.md).

## Documentation

- [Installing](docs/INSTALL.md): packages for each distribution, and
  uninstalling
- [How it works](docs/architecture.md): the settings page, the system
  service, and its D-Bus API
- [Building from source](docs/building.md), fixture mode, and debugging
  the service
- [Packaging](docs/packaging.md): local RPM builds with Anda and distro
  packaging workflows
- [Releasing](docs/releasing.md): CI and cutting a release
- [Translations](docs/translations.md): updating or adding a language

## License

Framework Settings is free software, licensed under the GNU General Public
License version 3 or (at your option) any later version. See
[LICENSE](LICENSE).

It uses [`framework_lib`](https://github.com/FrameworkComputer/framework-system),
which is BSD-3-Clause licensed. The icon is the cog from the Framework
Computer logo. The logo itself is in the public domain, but "Framework" is a
trademark of Framework Computer Inc., and this project isn't affiliated with
them.
