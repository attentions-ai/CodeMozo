package harbor.dockside

class Manifest {
    String port
    int lines

    String line() {
        "$port: $lines"  // => field ::Manifest.lines; field ::Manifest.port
    }
}
