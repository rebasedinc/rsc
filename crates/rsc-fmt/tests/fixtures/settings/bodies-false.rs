macro_rules! a {
    ($b:expr) => { c( $b ) };
    ($b:expr , $c:expr) => {
        c( $b , $c );
          d( );
    };
}
macro d($e:expr) { f( $e ) }
