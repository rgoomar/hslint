{-# LANGUAGE OverloadedRecordDot, LambdaCase, RecursiveDo, ViewPatterns, BangPatterns, TupleSections #-}
module M where
f (R { a = g y }) = 1
