- A confined agent on macOS can no longer open the machine's serial ports (`/dev/tty.*`, `/dev/cu.*`: Bluetooth and USB adapters, the debug
  console), even with `sandbox.write = /dev/pts` in the node's policy (G014 review).
