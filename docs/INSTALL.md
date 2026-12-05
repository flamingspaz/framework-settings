# Installing Framework Settings

Download the packages for your distribution from the
[latest release](https://github.com/flamingspaz/framework-settings/releases/latest).

## Which packages

The Arch, Ubuntu and Fedora releases are split into several packages (the
tarball and NixOS installs below cover everything). Every install needs the
base package, plus at least one of the interfaces:

| Package                           | What it is                                                     |
| --------------------------------- | -------------------------------------------------------------- |
| `frameworkd`                      | **Base.** The system service that talks to the hardware        |
| `framework-kcm`                   | The KDE System Settings module, for Plasma                     |
| `framework-gui`                   | The standalone **Framework Settings** app, for other desktops  |
| `framework-settings-translations` | _Optional._ Dutch, German, Spanish and French translations     |
| `framework-settings`              | Meta-package that installs all of the above                    |

So install the base package with `framework-kcm` on KDE Plasma, or with
`framework-gui` on other desktops (or both, or just `framework-settings`).
Both interfaces include English; add `framework-settings-translations` for
the other languages.
From a repository, installing `framework-kcm` or `framework-gui` pulls in the
base package for you (and, on Fedora, the translations too); when installing
downloaded package files, include the base package's file too, as in the
commands below.

## Tarball (other distributions)

For distributions without a package, each release also has a
`framework-kcm-<version>-x86_64.tar.gz` holding a prebuilt `usr/` tree. It
needs glibc 2.39 or newer, Qt 6.10 or newer, KF6 (KCMUtils, Kirigami,
CoreAddons, I18n), polkit, D-Bus and systemd.

```bash
$ sudo tar -C / --no-same-owner -xzf framework-kcm-<version>-x86_64.tar.gz
$ sudo systemctl daemon-reload
```

The KCM is installed to `/usr/lib/qt6/plugins`. If
`qtpaths6 --query QT_INSTALL_PLUGINS` prints a different directory (for
example `/usr/lib64/qt6/plugins`), move `plasma/kcms/systemsettings/kcm_framework.so`
there.

To uninstall, stop the service and remove the files the tarball installed:

```bash
$ sudo systemctl disable --now frameworkd
$ tar -tzf framework-kcm-<version>-x86_64.tar.gz | grep -v '/$' | sed 's|^|/|' | sudo xargs rm -f
```

## NixOS (nixpkgs)

As of NixOS 26.11 or Unstable, this project is included in nixpkgs directly.
You can enable the program by adding `programs.framework-settings.enable = true;`
to your `configuration.nix`.

To install only the standalone GUI without the KCM, override the
`framework-settings` package in your `configuration.nix` with
`withKcm = false`:

```nix
programs.framework-settings.package = pkgs.framework-settings.override {
  withGui = true;
  withKcm = false;
};
```

If you wish to receive faster updates, or are running an older version of NixOS,
you can use either the Flakes or nix-channel method below to install this
program instead. Note that if you use this method, you will need to compile
the project locally.

## NixOS (Flakes)

This project can be used by adding this repository as a flakes input
and using the provided NixOS module. The `stable` branch tracks the latest
release; use `main` instead for development builds. Below is a basic
`flake.nix` example:

```nix
{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    framework-settings = {
      url = "github:flamingspaz/framework-settings/stable";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
  outputs = { nixpkgs, framework-settings, ... }: {
    nixosConfigurations = {
      yourHost = nixpkgs.lib.nixosSystem {
        system = "x86_64-linux";
        modules = [
          ./hardware-configuration.nix
          framework-settings.nixosModules.framework-settings
          {
            programs.framework-settings.enable = true;
            # disable the nixpkgs version if present
            disabledModules = [ "programs/framework-settings.nix" ];
          }
          # rest of your system configuration here.
        ];
      };
    };
  };
}
```

To install only the standalone GUI without the KCM, add a module function to
the Flake example's `modules` list and override the package with
`withKcm = false`:

```nix
{ pkgs, ... }:
let
  packages = framework-settings.packages.${pkgs.stdenv.hostPlatform.system};
in
{
  programs.framework-settings.package = packages.framework-settings.override {
    withGui = true;
    withKcm = false;
  };
}
```

## NixOS (nix-channel)

For non-Flake configs, you can add this repository as a channel on your system.

```bash
$ sudo nix-channel --add https://github.com/flamingspaz/framework-settings/archive/stable.tar.gz framework-settings
$ sudo nix-channel --update
```

After adding the channel, you can add the following to your `configuration.nix`:

```nix
{ config, pkgs, ...}:
let
  framework-settings = import <framework-settings> { inherit pkgs; };
in
{
  imports = [
    ./hardware-configuration.nix
    framework-settings.nixosModules.framework-settings
  ];
  programs.framework-settings.enable = true;
  # disable the nixpkgs version if present
  disabledModules = [ "programs/framework-settings.nix" ];
  # rest of your system configuration here.
}
```

To install only the standalone GUI without the KCM, override the
`framework-settings` package in your `configuration.nix` with
`withKcm = false`:

```nix
programs.framework-settings.package = framework-settings.packages.framework-settings.override {
  withGui = true;
  withKcm = false;
};
```

## Arch Linux

```sh
# KDE Plasma: base package + System Settings module
sudo pacman -U frameworkd-*.pkg.tar.zst framework-kcm-*.pkg.tar.zst

# Other desktops: base package + standalone app
sudo pacman -U frameworkd-*.pkg.tar.zst framework-gui-*.pkg.tar.zst

# Everything, including the framework-settings meta-package
sudo pacman -U framework-*.pkg.tar.zst frameworkd-*.pkg.tar.zst

# Optional: non-English translations
sudo pacman -U framework-settings-translations-*.pkg.tar.zst
```

Then enable the service so settings are re-applied at boot:

```sh
sudo systemctl enable --now frameworkd
```

## Ubuntu 26.04

```sh
# KDE Plasma: base package + System Settings module
sudo apt install ./frameworkd_*.deb ./framework-kcm_*.deb

# Other desktops: base package + standalone app
sudo apt install ./frameworkd_*.deb ./framework-gui_*.deb

# Everything, including the framework-settings meta-package
sudo apt install ./framework-*.deb ./frameworkd_*.deb

# Optional: non-English translations
sudo apt install ./framework-settings-translations_*.deb
```

The `frameworkd` package configures and enables the background service.

## Fedora

The packages are available in [Terra](https://terrapkg.com). dnf pulls in the
base package automatically:

```sh
# KDE Plasma: System Settings module
sudo dnf install framework-kcm

# Other desktops: standalone app
sudo dnf install framework-gui

# Everything
sudo dnf install framework-settings
```

## After installing

Then open **System Settings → System → Framework Laptop**, or launch
**Framework Settings** on other desktops.

The `frameworkd` service starts on its own when you open the settings
page. Enabling it also starts it at boot, so settings the hardware forgets
(touchpad feedback, click force, charge speed) are applied again after a
restart.

## Uninstalling

For a repository-managed installation, remove only the package you
explicitly installed (`framework-settings` for the full suite, or
`framework-kcm` or `framework-gui` for a single interface). Let the package manager remove
unneeded dependencies with `sudo pacman -Rns <package>` on Arch or
`sudo apt remove <package> && sudo apt autoremove` on Debian-based systems.

When installing the release files directly with `pacman -U` or from local
`.deb` files using `apt install`, every package you listed may be marked as
explicitly installed. Remove all of them; for the full suite:

```sh
# Arch Linux
sudo pacman -Rns framework-settings framework-gui framework-kcm framework-settings-translations frameworkd

# Debian-based systems
sudo apt remove framework-settings framework-gui framework-kcm framework-settings-translations frameworkd
```

Removing `frameworkd` also deletes the settings it re-applies at boot
(`/var/lib/frameworkd`) on Arch and Fedora. Debian-based systems keep them
until you purge the package (`sudo apt purge frameworkd`). Charge schedules
live in your home directory, so turn them off on the **Schedule** tab before
uninstalling, or they keep running.
