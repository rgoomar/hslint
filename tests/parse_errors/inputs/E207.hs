{-# LANGUAGE CPP, TypeFamilies, CApiFFI, ImplicitParams #-}
module M where
f3 :: ((?lo=c :: CallStack) => () -> IO ()) -> IO f3
