{
  description = "A fast Rust drop-in replacement for HLint, the Haskell linter";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  };

  outputs = { self, nixpkgs }:
    let
      systems = [
        "aarch64-darwin"
        "x86_64-darwin"
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = f: nixpkgs.lib.genAttrs systems (system: f nixpkgs.legacyPackages.${system});

      mkHslint = pkgs:
        pkgs.rustPlatform.buildRustPackage {
          pname = "hslint";
          version = "0.2.0";
          src = pkgs.lib.cleanSourceWith {
            src = self;
            filter = path: type:
              let base = baseNameOf path;
              in !(base == ".refs" || base == "target" || base == "result");
          };
          cargoLock.lockFile = ./Cargo.lock;
          # Integration tests invoke the compiled binary and expect tests/ inputs.
          doCheck = true;
          meta = with pkgs.lib; {
            description = "A fast Rust port of HLint, the Haskell linter";
            homepage = "https://github.com/rgoomar/hslint";
            license = licenses.bsd3;
            mainProgram = "hslint";
            platforms = platforms.unix;
          };
        };

      mkHlintShim = pkgs: hslint:
        pkgs.runCommand "hlint-via-hslint-${hslint.version}" {
          meta = hslint.meta // { mainProgram = "hlint"; };
        } ''
          mkdir -p $out/bin
          ln -s ${hslint}/bin/hslint $out/bin/hlint
          ln -s ${hslint}/bin/hslint $out/bin/hslint
        '';
    in
    {
      packages = forAllSystems (pkgs:
        let
          hslint = mkHslint pkgs;
          hlint = mkHlintShim pkgs hslint;
        in
        {
          inherit hslint hlint;
          default = hslint;
        });

      apps = forAllSystems (pkgs: {
        default = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.hslint}/bin/hslint";
        };
        hlint = {
          type = "app";
          program = "${self.packages.${pkgs.stdenv.hostPlatform.system}.hlint}/bin/hlint";
        };
      });

      overlays = {
        default = final: prev: {
          hslint = mkHslint final;
        };
        # Replaces `pkgs.hlint` with a symlink to `hslint`.
        hlint = final: prev:
          let hslint = mkHslint final;
          in {
            inherit hslint;
            hlint = mkHlintShim final hslint;
          };
      };
    };
}
