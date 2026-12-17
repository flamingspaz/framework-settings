{
  lib,
  pkg-config,
  rustPlatform,
  libgit2,
  udev,

  version,
}:

rustPlatform.buildRustPackage {
  pname = "frameworkd";
  src = ../../../daemon;
  inherit version;

  __structuredAttrs = true;
  strictDeps = true;

  cargoLock = {
    lockFile = ../../../daemon/Cargo.lock;
    outputHashes = {
      "framework_lib-0.6.7" = "sha256-r/WkdEmvz9Rva6e2to+Tp2oXCLzK94P2odL/o/4GM1A=";
    };
  };

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [
    libgit2
    udev
  ];

  meta = {
    description = "DBus daemon for framework configuration";
    homepage = "https://github.com/flamingspaz/framework-settings";
    license = lib.licenses.gpl3Plus;
    mainProgram = "frameworkd";
    platforms = lib.platforms.linux;
  };
}
