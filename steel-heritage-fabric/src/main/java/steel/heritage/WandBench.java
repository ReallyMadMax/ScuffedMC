package steel.heritage;

import net.fabricmc.api.ModInitializer;
import net.minecraft.core.BlockPos;
import net.minecraft.core.Direction;
import net.minecraft.core.Registry;
import net.minecraft.core.registries.BuiltInRegistries;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.world.InteractionResult;
import net.minecraft.world.MenuProvider;
import net.minecraft.world.SimpleMenuProvider;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.inventory.ContainerLevelAccess;
import net.minecraft.world.inventory.CraftingMenu;
import net.minecraft.world.item.BlockItem;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.context.BlockPlaceContext;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.HorizontalDirectionalBlock;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.phys.BlockHitResult;

public final class WandBench implements ModInitializer {
    static final Identifier ID = Identifier.parse("steel_heritage:wand_crafting_bench");
    static final Block BLOCK = new BenchBlock(BlockBehaviour.Properties.ofFullCopy(Blocks.CRAFTING_TABLE)
            .setId(ResourceKey.create(Registries.BLOCK, ID)));

    @Override public void onInitialize() {
        Registry.register(BuiltInRegistries.BLOCK, ID, BLOCK);
        var item = new BlockItem(BLOCK, new Item.Properties().useBlockDescriptionPrefix()
                .setId(ResourceKey.create(Registries.ITEM, ID)));
        item.registerBlocks(Item.BY_BLOCK, item);
        Registry.register(BuiltInRegistries.ITEM, ID, item);
    }

    public static final class BenchBlock extends HorizontalDirectionalBlock {
        BenchBlock(Properties properties) {
            super(properties);
            registerDefaultState(stateDefinition.any().setValue(FACING, Direction.NORTH));
        }

        @Override protected void createBlockStateDefinition(StateDefinition.Builder<Block, BlockState> builder) {
            builder.add(FACING);
        }

        @Override public BlockState getStateForPlacement(BlockPlaceContext context) {
            return defaultBlockState().setValue(FACING, context.getHorizontalDirection().getOpposite());
        }

        @Override protected InteractionResult useWithoutItem(BlockState state, Level level, BlockPos pos,
                                                             Player player, BlockHitResult hit) {
            if (!level.isClientSide()) player.openMenu(getMenuProvider(state, level, pos));
            return InteractionResult.SUCCESS;
        }

        @Override protected MenuProvider getMenuProvider(BlockState state, Level level, BlockPos pos) {
            var access = ContainerLevelAccess.create(level, pos);
            return new SimpleMenuProvider((id, inventory, player) -> new CraftingMenu(id, inventory, access) {
                @Override public boolean stillValid(Player user) {
                    return stillValid(access, user, BLOCK);
                }
            }, getName());
        }
    }
}
