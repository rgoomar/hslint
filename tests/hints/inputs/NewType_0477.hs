{-# LANGUAGE RankNTypes #-}; data instance Foo Int = forall a. Show a => Foo a
