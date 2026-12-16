pub trait RegistersArbitrary:
    Registers<
        Read: for<'a> Arbitrary<'a>,
        Write: for<'a> Arbitrary<'a>,
        Other: ArbitraryVectorRegisterType,
    >
{
}
