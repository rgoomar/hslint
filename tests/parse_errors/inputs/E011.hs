{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo #-}
module M where
f (x { a = b.c }) = 1
