pub trait Writer:
    Formatter<
        Data0 = ValueType0,
        Data1 = ValueType1,
        Data2 = ValueType2,
        Data3 = ValueType3,
        Data4 = ValueType4,
        Data5 = ValueType5,
    > + Send
{
}
