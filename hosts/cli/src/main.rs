//! `workpiece`: the command line scripts and agents build parts with.
//! What each command does is the library [`workpiece_make`], which the
//! application in a browser runs too, and the program around it its
//! [`workpiece_make::program`]: this is that program by itself.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(workpiece_make::program::run(&args, false));
}
