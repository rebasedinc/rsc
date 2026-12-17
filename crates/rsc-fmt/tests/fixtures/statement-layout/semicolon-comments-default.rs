const   A: PRegSet=PRegSet::empty( ).with(px_reg(16))
        .with( px_reg(31) )
  // Note: an item.
;
static   B: u32=1
  // Note: a static.
  ;
const C: u32 = 1 /* block */ ;
const D: u32 = 1 // same line
;
fn f() {
    let   saves=PRegSet::empty( ).with(px_reg(16))
  // Note: a binding.
    ;
    call( 1 ).method( 2 )
  // Note: a statement.
    ;
    let x = 1 /* block */ ;
    return   call( 1 )
        // Note: a jump.
        ;
}

const DEFAULT_CALLEE_SAVES: PRegSet = PRegSet::empty()
    // Integer registers.
    .with(px_reg(16))
    .with(px_reg(31))
    // Note: no float/vector registers are callee-saved.
;

fn kinds() {
    loop {
        value   =   compute( 1 ) /* two */ ;
        value   +=   1 // three
        ;
        break   'outer /* four */ ;
        continue /* five */ ;
        object.field   =   2 /* six */ ;
        let   Some( x )=y   else { return   } /* seven */ ;
        x  .  await /* eight */ ;
        fallible( 1 )  ? /* nine */ ;
        ( a , b )   =   pair( ) /* ten */ ;
        if   a { b( ) }   else { c( ) } /* eleven */ ;
        match   a { _=>1 } /* twelve */ ;
        unsafe { call( ) } /* fourteen */ ;
        return /* fifteen */ ;
    }
}

fn wide() {
    let value = first_function_with_a_long_name(
        first_argument_with_a_long_name,
        second_argument_with_a_long_name,
        third,
    )
    // Note: too wide.
    ;
    let value = first_function_with_a_long_name(
        first_argument_with_a_long_name,
        second_argument_with_a_long_name,
    ) /* wide */;
}
