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
    in
    {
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
            packages = [ rustToolchain ];

            # wgpu dlopens the Vulkan loader at runtime on Linux, so it has
            # to be on the library path. macOS goes through Metal.
            env = lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
              LD_LIBRARY_PATH = lib.makeLibraryPath [ pkgs.vulkan-loader ];
            };
          };
        }
      );
    };
}
