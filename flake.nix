{
  description = "Alunan development shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";

  outputs =
    { nixpkgs, ... }:
    let
      systems = [
        "aarch64-darwin"
        "aarch64-linux"
        "x86_64-linux"
      ];

      version = "23.1.8";
      llvmArchive = pkgs: pkgs.fetchurl {
        url = "https://github.com/llvm/llvm-project/releases/download/llvmorg-${version}/llvm-project-${version}.src.tar.xz";
        hash = "sha256-PCnj4/MbAd+Rb6u781kLsZAeboj5baoYkflyKjORZDM=";
      };
      llvmSource = pkgs: pkgs.srcOnly {
        pname = "llvm-project";
        inherit version;
        stdenv = pkgs.stdenvNoCC;
        src = llvmArchive pkgs;
      };
      llvmOverlay = _: pkgs: {
        llvmPackages_alunan = (pkgs.mkLLVMPackages {
          name = "alunan";
          inherit version;
          officialRelease = { };
          monorepoSrc = llvmSource pkgs;
        }).value;
      };
    in
    {
      devShells = nixpkgs.lib.genAttrs systems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system}.extend llvmOverlay;
          llvmPackages = pkgs.llvmPackages_alunan;
          alunanOpt = llvmPackages.stdenv.mkDerivation {
            pname = "alunan-opt";
            inherit version;
            src = ./src/adr_0039_native_backend/mlir;
            nativeBuildInputs = [ pkgs.cmake pkgs.ninja llvmPackages.mlir.out ];
            buildInputs = [ llvmPackages.mlir llvmPackages.llvm ];
          };
          mkShell = pkgs.mkShell.override { inherit (llvmPackages) stdenv; };
        in
        {
          # Use Xcode for the distributable tools to avoid linking Nix store libraries.
          release = pkgs.mkShellNoCC {
            packages = [ pkgs.cmake pkgs.ninja pkgs.python3 pkgs.rustup pkgs.git ];
            RUSTUP_TOOLCHAIN = "1.99.1";
            LLVM_SOURCE_DIR = llvmSource pkgs;
          };
          default = mkShell {
            packages = [
              alunanOpt
              llvmPackages.llvm.out
              llvmPackages.mlir.out
              pkgs.cmake
              pkgs.ninja
              pkgs.zig
              pkgs.wasm-tools
              pkgs.wasmtime
              pkgs.python3
              pkgs.rustc
              pkgs.cargo
              # Bridge packages select their pinned tools through rustup which.
              (pkgs.runCommand "alunan-rustup" { } ''
                mkdir -p $out/bin
                ln -s ${pkgs.rustup}/bin/rustup $out/bin/rustup
              '')
            ];
          };
        }
      );
    };
}
