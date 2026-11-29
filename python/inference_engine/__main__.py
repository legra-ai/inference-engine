"""Launch the same native command as the Rust and npm executables."""
import sys
from . import _native


def main():
    raise SystemExit(_native.run_cli(sys.argv[1:]))


if __name__ == "__main__":
    main()
