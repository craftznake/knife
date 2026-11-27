{
  description = "Knife - A Rust-based CLI tool";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    { nixpkgs, rust-overlay, ... }:
    let
      systems = [
        "aarch64-darwin"
        "x86_64-darwin"
      ];

      pkgsFor =
        system:
        import nixpkgs {
          inherit system;
          overlays = [ rust-overlay.overlays.default ];
        };

      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);

      rustToolchain =
        pkgs:
        pkgs.rust-bin.stable.latest.minimal.override {
          extensions = [
            "rust-src"
            "rustfmt"
            "clippy"
            "rust-analyzer"
          ];
        };

      package =
        pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "knife";
          version = cargoToml.package.version;
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
        };
    in
    {
      devShells = nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = pkgsFor system;
        in
        {
          default = pkgs.mkShell {
            packages = [
              (rustToolchain pkgs)
              pkgs.cargo-insta 
            ];

            env.RUST_BACKTRACE = "1";
          };
        }
      );

      packages = nixpkgs.lib.genAttrs systems (
        system: {
          default = package (pkgsFor system);
        }
      );

      formatter = nixpkgs.lib.genAttrs systems (system: (pkgsFor system).nixfmt-tree);
    };
}
