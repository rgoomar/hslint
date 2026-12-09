{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo, ViewPatterns, BangPatterns, TupleSections #-}
module M where
f (R { a.b = 1 }) = 1
