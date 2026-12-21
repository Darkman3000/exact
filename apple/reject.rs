/// Format the diagnostic only on failure. Plain build errors stay strings in
/// the leaf checks and become internal failures at the operation boundary.
/// An error expression keeps the check's own error type and class.
#[macro_export]
macro_rules! reject_if {
    ($invalid:expr => $message:literal $(, $arg:expr)* $(,)?) => {
        $crate::reject_if! { $invalid => format!($message $(, $arg)*).into() }
    };
    ($invalid:expr => $error:expr) => {
        if $invalid {
            return Err($error);
        }
    };
}
