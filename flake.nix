{
  description = "Ember, a GPU smoke renderer for rox's render targets";

  # The same inputs as rox's flake, so flake.lock can carry rox's pins and
  # nothing new downloads.
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    # nixpkgs 26.11 dropped x86_64-darwin and refuses to evaluate for it.
    nixpkgs-x86_64-darwin.url = "github:NixOS/nixpkgs/nixpkgs-26.05-darwin";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    {
      nixpkgs,
      nixpkgs-x86_64-darwin,
      rust-overlay,
      ...
    }:
    let
      lib = nixpkgs.lib;
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      pkgsFor =
        system:
        (if system == "x86_64-darwin" then nixpkgs-x86_64-darwin else nixpkgs).legacyPackages.${system};
      forEachSystem = f: lib.genAttrs systems (system: f (pkgsFor system));

      # wgpu dlopens the Vulkan loader on Linux, from code inside the binary,
      # so the binary's own runpath is searched. macOS goes through Metal.
      runtimeLibs = pkgs: lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.vulkan-loader ];

      # The package is the folder rox installs: share/roxr-ember holds plugin.json,
      # the binary it names and the screenshots its manifest lists, the same
      # layout scripts/package.sh makes in dist/roxr-ember. Copying that folder
      # into rox's plugins folder installs it.
      mkEmber =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "roxr-ember";
          version = (lib.importTOML ./Cargo.toml).package.version;
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./plugin.json
              ./previews
              ./src
              ./examples
            ];
          };

          cargoLock.lockFile = ./Cargo.lock;

          # The renderer only. The preview feature and the examples stay out.
          cargoBuildFlags = [
            "--bin"
            "roxr-ember"
          ];

          # The tests draw on a GPU, which the build sandbox doesn't have.
          doCheck = false;

          nativeBuildInputs = lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.patchelf ];

          postInstall = ''
            mkdir -p $out/share/roxr-ember
            mv $out/bin/roxr-ember $out/share/roxr-ember/roxr-ember
            install -Dm644 plugin.json $out/share/roxr-ember/plugin.json
            install -Dm644 -t $out/share/roxr-ember/previews previews/*
            ln -s ../share/roxr-ember/roxr-ember $out/bin/roxr-ember
          '';

          # The loader is unused at link time, so the fixup phase's rpath shrink
          # would strip it. Append it after that runs, as rox's package does.
          postFixup = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
            patchelf --add-rpath ${lib.makeLibraryPath (runtimeLibs pkgs)} $out/share/roxr-ember/roxr-ember
          '';

          meta = {
            description = "A GPU smoke and flame renderer for rox's render targets";
            mainProgram = "roxr-ember";
            platforms = systems;
          };
        };
    in
    {
      packages = forEachSystem (
        pkgs:
        let
          ember = mkEmber pkgs;
        in
        {
          default = ember;
          roxr-ember = ember;
        }
      );

      apps = forEachSystem (pkgs: {
        default = {
          type = "app";
          program = "${mkEmber pkgs}/share/roxr-ember/roxr-ember";
          meta.description = "Ember, which runs under rox and exits without it";
        };
      });

      devShells = forEachSystem (
        pkgs:
        let
          rustToolchain =
            (pkgs.extend rust-overlay.overlays.default).rust-bin.stable.latest.default.override
              {
                extensions = [
                  "rust-analyzer"
                  "rust-src"
                ];
              };
        in
        {
          default = pkgs.mkShell {
            packages = [
              rustToolchain
            ]
            ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [
              # scripts/package.sh gives the binary its runpath with it.
              pkgs.patchelf
              # The preview's audio output: cpal links ALSA, found through
              # pkg-config.
              pkgs.pkg-config
              pkgs.alsa-lib
            ];

            # Binaries cargo builds here find the Vulkan loader through the
            # library path, and the preview its window system: winit dlopens
            # Wayland and xkbcommon. scripts/package.sh writes the loader's
            # folder into the binary as its runpath.
            env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              LD_LIBRARY_PATH = lib.makeLibraryPath (
                runtimeLibs pkgs
                ++ [
                  pkgs.wayland
                  pkgs.libxkbcommon
                ]
              );
              EMBER_RUNPATH = lib.makeLibraryPath (runtimeLibs pkgs);
            };
          };
        }
      );
    };
}
