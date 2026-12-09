{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}
module M where
f (R { a = b.c, d = (\x -> x) }) = 1
