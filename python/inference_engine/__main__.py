"""Launch the same native command as the Rust and npm executables."""
import sys
import signal
from . import _native


def main():
    # Python defers KeyboardInterrupt while the native command is blocked in I/O.
    # A standalone CLI uses the OS interrupt action instead of waiting for EOF.
    signal.signal(signal.SIGINT, signal.SIG_DFL)
    raise SystemExit(_native.run_cli(sys.argv[1:]))


if __name__ == "__main__":
    main()
