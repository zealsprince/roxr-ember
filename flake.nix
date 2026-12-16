{
  description = "Ember, a GPU smoke renderer for rox's render targets";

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
      forSystems = names: f: lib.genAttrs names (system: f (pkgsFor system));

      # wgpu dlopens the Vulkan loader on Linux, so the binary's own runpath is searched.
      runtimeLibs = pkgs: lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.vulkan-loader ];

      platformKey =
        pkgs:
        let
          host = pkgs.stdenv.hostPlatform;
        in
        "${if host.isDarwin then "macos" else host.parsed.kernel.name}-${host.parsed.cpu.name}";

      builds = (lib.importJSON ./renderer.json).entry.native;
      entryFor = pkgs: builds.${platformKey pkgs};

      # The dev shell runs on every system. A package needs a build the manifest lists.
      packaged = lib.filter (system: builds ? ${platformKey (pkgsFor system)}) systems;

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
              ./renderer.json
              ./previews
              ./src
              ./examples
            ];
          };

          cargoLock.lockFile = ./Cargo.lock;

          cargoBuildFlags = [
            "--bin"
            "roxr-ember"
          ];

          # The tests draw on a GPU, which the build sandbox doesn't have.
          doCheck = false;

          nativeBuildInputs = [
            pkgs.jq
          ]
          ++ lib.optionals pkgs.stdenv.hostPlatform.isLinux [ pkgs.patchelf ];

          postInstall = ''
            install -Dm755 $out/bin/roxr-ember $out/share/zealsprince-ember/${entryFor pkgs}
            rm $out/bin/roxr-ember
            jq --arg key ${platformKey pkgs} '.entry.native |= with_entries(select(.key == $key))' \
              renderer.json > $out/share/zealsprince-ember/renderer.json
            install -Dm644 -t $out/share/zealsprince-ember/previews previews/*
            ln -s ../share/zealsprince-ember/${entryFor pkgs} $out/bin/roxr-ember
          '';

          # The fixup phase's rpath shrink would strip the loader, unused at link time, so it's added after.
          postFixup = lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
            patchelf --add-rpath ${lib.makeLibraryPath (runtimeLibs pkgs)} $out/share/zealsprince-ember/${entryFor pkgs}
          '';

          meta = {
            description = "A GPU smoke and flame renderer for rox's render targets";
            mainProgram = "roxr-ember";
            platforms = packaged;
          };
        };
    in
    {
      packages = forSystems packaged (
        pkgs:
        let
          ember = mkEmber pkgs;
        in
        {
          default = ember;
          roxr-ember = ember;
        }
      );

      apps = forSystems packaged (pkgs: {
        default = {
          type = "app";
          program = "${mkEmber pkgs}/share/zealsprince-ember/${entryFor pkgs}";
          meta.description = "Ember, which runs under rox and exits without it";
        };
      });

      devShells = forSystems systems (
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
              pkgs.patchelf
              pkgs.pkg-config
              pkgs.alsa-lib
            ];

            # winit dlopens Wayland and xkbcommon.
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
